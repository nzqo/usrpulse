use axum::{
    extract::{
        ws::{Message, WebSocket},
        State, WebSocketUpgrade,
    },
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use tokio::sync::{broadcast, mpsc, Mutex};

use crate::extractors::Json;
use crate::updates::Update;
use crate::usrp_controller::spawn_worker;
use crate::{
    cli::AppConfig,
    commands::{Command, SyncConfig, SyncReportConfig, TransmissionConfig, TuningConfig},
};

/// Number of TX task that may be queued
const TASK_QUEUE_SIZE: usize = 100;
const PROG_QUEUE_SIZE: usize = 100;

// --------------------------------------------------------------------------
// Public endpoint functions
// --------------------------------------------------------------------------
/// API endpoint to tune the USRP
pub async fn queue_retune_task(
    State(ref state): State<CommandServerState>,
    Json(config): Json<TuningConfig>,
) -> Response {
    tracing::info!("Enqueueing tuning command: {:#?}", config);

    // Lock the task lifecycle state to ensure no concurrent modifications
    let mut life_cycle_state = state.life_cycle_state.lock().await;

    // Attempt to queue the task for the worker thread and handle errors
    if let Err(err_response) = send_command(&mut life_cycle_state, Command::Tune(config)).await {
        return err_response;
    }

    // Return a success response if there was no error
    let success_response = Json(json!({
        "status": "success",
        "message": "Tuning command enqueued successfully.",
    }));

    (StatusCode::ACCEPTED, success_response).into_response()
}

pub async fn queue_sync_task(
    State(ref state): State<CommandServerState>,
    Json(config): Json<SyncConfig>,
) -> Response {
    tracing::info!("Enqueueing synchronization command: {:#?}", config);

    // Lock the task lifecycle state to ensure no concurrent modifications
    let mut life_cycle_state = state.life_cycle_state.lock().await;

    // Attempt to queue the task for the worker thread and handle errors
    if let Err(err_response) =
        send_command(&mut life_cycle_state, Command::Synchronize(config)).await
    {
        return err_response;
    }

    // Return a success response if there was no error
    let success_response = Json(json!({
        "status": "success",
        "message": "Synchronization command offloaded to USRP worker.",
    }));

    (StatusCode::ACCEPTED, success_response).into_response()
}

pub async fn queue_sync_report_task(
    State(ref state): State<CommandServerState>,
    Json(config): Json<SyncReportConfig>,
) -> Response {
    tracing::info!(
        "Enqueueing synchronization report command:\n{:#?}.\n\
        Report will be sent to connected websockets.",
        config
    );

    // Lock the task lifecycle state to ensure no concurrent modifications
    let mut life_cycle_state = state.life_cycle_state.lock().await;

    // Attempt to queue the task for the worker thread and handle errors
    if let Err(err_response) =
        send_command(&mut life_cycle_state, Command::ReportSyncState(config)).await
    {
        return err_response;
    }

    // Return a success response if there was no error
    let success_response = Json(json!({
        "status": "success",
        "message": "Synchronization report command enqueued successfully.",
    }));

    (StatusCode::ACCEPTED, success_response).into_response()
}

/// API endpoint to queue a new transmission task for processing.
///
/// This endpoint adds a task to the internal task queue, which will be processed
/// by the worker thread. If the task queue fails, it will reset the entire state
/// to ensure robustness.
pub async fn queue_transmission_task(
    State(ref state): State<CommandServerState>,
    Json(config): Json<TransmissionConfig>,
) -> Response {
    tracing::info!("Enqueueing transmission command: {:?}", config);

    // Lock the task lifecycle state to ensure no concurrent modifications
    let mut life_cycle_state = state.life_cycle_state.lock().await;

    // Attempt to queue the task for the worker thread and handle errors
    if let Err(response) = send_command(&mut life_cycle_state, Command::Transmit(config)).await {
        return response; // Return the error response directly
    }

    // Return a success response
    let success_response = Json(json!({
        "status": "success",
        "message": "Transmission command enqueued successfully.",
    }));

    (StatusCode::ACCEPTED, success_response).into_response()
}

/// API endpoint to perform a full reset of the transmission task state.
///
/// This endpoint resets all task-related queues and the worker thread,
/// clearing out any pending tasks or progress updates. It is useful in cases
/// of failure or when reinitialization is required.
pub async fn reset_transmission_task_state(
    State(ref mut state): State<CommandServerState>,
) -> Response {
    tracing::trace!("Resetting transmission task API state");

    // Lock the lifecycle state for exclusive access to reset the task state
    let mut life_cycle_state = state.life_cycle_state.lock().await;
    life_cycle_state.reset().await;

    // Return a success response
    let success_response = Json(json!({
        "status": "success",
        "message": "Transmission task state reset successfully."
    }));

    (StatusCode::OK, success_response).into_response()
}

/// WebSocket endpoint to stream task status updates in real-time.
///
/// This endpoint upgrades the connection to a WebSocket and begins streaming
/// task progress updates to the connected client. It allows for real-time monitoring
/// of task execution.
pub async fn stream_task_status_updates(
    ws: WebSocketUpgrade,
    State(task_state): State<CommandServerState>,
) -> Response {
    tracing::trace!("Received websocket subscription to status updates.");
    ws.on_upgrade(|socket| report_task_status(socket, task_state))
}

// --------------------------------------------------------------------------
// Internal implementation of state
// --------------------------------------------------------------------------
/// Publicly accessible state for our command server, wrapping the internal
/// lifecycle state for safe shared access across threads. Additional layer
/// of indirection to allow modification of the lifecycle state, e.g. state
/// reset by replacing the state *behind* the Arc.
#[derive(Clone)]
pub struct CommandServerState {
    life_cycle_state: Arc<Mutex<LifeCycleState>>, // Shared lifecycle state
}

impl CommandServerState {
    pub fn new(config: AppConfig) -> Self {
        Self {
            life_cycle_state: Arc::new(Mutex::new(LifeCycleState::new(config))),
        }
    }
}

/// Struct representing the internal state of our webserver. This includes
/// queues to communicate with the USRP handler thread, handles to control
/// it, as well as a queue to inform the report broker of status updates.
#[rustfmt::skip]
struct LifeCycleState {
    command_queue   : mpsc::Sender<Command>,      // Queue for tasks to be processed sequentially
    progress_queue  : broadcast::Sender<Update>,  // Queue for broadcasting task progress updates
    shutdown_signal : Arc<AtomicBool>,            // Signal to notify worker thread for shutdown
    worker_handle   : Option<JoinHandle<()>>,     // Handle to worker thread for awaiting completion
    app_config      : AppConfig,                  // Application level config
}

/// Default implementation for `TaskLifeCycleState`
/// initializing the worker thread and queues.
impl LifeCycleState {
    fn new(app_config: AppConfig) -> Self {
        // Create a queue for transmitting tasks between the API and the worker thread
        let (cmd_queue_tx, cmd_queue_rx) = mpsc::channel(TASK_QUEUE_SIZE);
        let (progress_queue_tx, _) = broadcast::channel(PROG_QUEUE_SIZE);

        // Create a shutdown signal for the worker thread
        let shutdown_signal = Arc::new(AtomicBool::new(false));

        // Spawn the worker thread to process transmission tasks
        let worker_handle = spawn_worker(
            cmd_queue_rx,
            progress_queue_tx.clone(),
            shutdown_signal.clone(),
            app_config.mockmode,
            app_config.usrp_addr.clone(),
        );

        LifeCycleState {
            command_queue: cmd_queue_tx,
            progress_queue: progress_queue_tx,
            shutdown_signal,
            worker_handle: Some(worker_handle),
            app_config,
        }
    }
}

impl LifeCycleState {
    /// Gracefully reset the task lifecycle state.
    ///
    /// This will shut down the current worker thread, clear task and progress queues,
    /// and reset the state, including restarting the worker thread. All websockets
    /// subscribed to the progress queue will also be closed as a consequence of queues
    /// closing. Essentially, this performs a full reset of the transmission task state.
    async fn reset(&mut self) {
        tracing::info!(
            "Resetting task lifecycle state; Restarting worker and reinstantiating queues."
        );

        // Notify the worker thread to shut down
        self.shutdown_signal.store(true, Ordering::Relaxed);

        // Await the current worker thread's completion
        if let Some(handle) = self.worker_handle.take() {
            if let Err(err) = handle.join() {
                tracing::error!("Worker thread panicked: {:?}", err);
            }
        }

        // Overwrite self with a new instance to fully re-initialize.
        *self = Self::new(self.app_config.clone());
        tracing::trace!("Lifecycle state reset finished.");
    }
}

// --------------------------------------------------------------------------
// Internal implementations of task reporting
// --------------------------------------------------------------------------

/// Command send helper
/// -------------------
///
/// Sends specified command to the USRP handler thread and handles errors.
async fn send_command(
    life_cycle_state: &mut LifeCycleState, // Replace with your actual type
    command: Command,
) -> Result<(), Response> {
    match life_cycle_state.command_queue.send(command).await {
        Ok(_) => Ok(()), // Success case
        Err(e) => {
            tracing::error!(
                "Failed to send task to worker thread, likely broken pipe. \
                Resetting the USRP handler state. Error: {:?}",
                e
            );

            // Reset the internal lifecycle state to a clean state
            life_cycle_state.reset().await;

            // Return an error response
            let error_response = Json(json!({
                "error": "Failed to enqueue tuning command",
                "message": format!("{:?}", e),
            }));

            Err((StatusCode::INTERNAL_SERVER_ERROR, error_response).into_response())
        }
    }
}

/// Task Status reporting function
///
/// # Description
///
/// Sends periodic updates at a configurable reporting period. Updates are only
/// sent on state changes and will continue until the websocket is closed.
///
async fn report_task_status(mut socket: WebSocket, state: CommandServerState) {
    // Consume updates from the queue and forward them to the websocket
    let life_cycle_state = state.life_cycle_state.lock().await;
    let mut receiver = life_cycle_state.progress_queue.subscribe();
    drop(life_cycle_state);

    loop {
        // Receive progresss report
        let progress = match receiver.recv().await {
            Ok(progress) => progress,
            Err(e) => {
                tracing::info!("Error receiving from progress queue; Error: {}", e);
                match e {
                    broadcast::error::RecvError::Closed => return,
                    broadcast::error::RecvError::Lagged(_) => {
                        // Drop all stashed messages
                        while let Err(broadcast::error::TryRecvError::Lagged(_)) =
                            receiver.try_recv()
                        {
                            tracing::warn!("Lagging in update queue detected; dropping ...");
                        }
                        continue;
                    }
                }
            }
        };

        // And forwrd to websocket
        if socket
            .send(Message::Text(progress.to_json()))
            .await
            .is_err()
        {
            tracing::info!("Client disconnected.");
            return;
        }
    }
}
