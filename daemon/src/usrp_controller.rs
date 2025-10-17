/**
 * It's best to have the USRP be controlled in a single thread. This guarantees
 * that this thread is the sole owner of the device and allows prioritizing the
 * transmissions to run without interruption.
 *
 * In this module, we implement the thread that handles commands from the server
 * by dispatching them to approriate ones on the USRP.
 */
use memmap2::Mmap;
use std::fs::File;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use tokio::sync::{broadcast, mpsc};
use uhd_lib::usrp::AnyUsrp;
use uhd_lib::util::system_time_to_human_readable;

use crate::commands::{
    Command, SyncConfig, SyncReportConfig, SyncSource, TransmissionConfig, TuningConfig,
};
use crate::updates::{SyncReport, Synchronizing, Transmitting, Tuning, Update};

use uhd_lib::errors::UsrpError;
use uhd_lib::types::{TxMetadata, UsrpAddress};
use uhd_lib::{Transmitter, Uninitialized, Usrp};

/**
 * Enum to bundle possible results from a command dispatch.
 */
#[derive(Debug)]
pub enum CommandResult {
    Success,
    Reset,
    Error(UsrpError),
}

/**
 * Spawn the worker thread
 * -----------------------
 *
 * The worker remains active and waiting for commands until stop_signal is set.
 * While performing a command, it will periodically send progress updates into
 * the reporting_queue.
 */
pub fn spawn_worker(
    mut cmd_queue: mpsc::Receiver<Command>,
    reporting_queue: broadcast::Sender<Update>,
    stop_signal: Arc<AtomicBool>,
    mockmode: bool,
    addr: UsrpAddress,
) -> std::thread::JoinHandle<()> {
    tracing::trace!("Spawning worker thread for handling USRP commands");

    std::thread::spawn(move || {
        loop {
            tracing::trace!("Awaiting initialization command to set up USRP.");
            let usrp = initialize_usrp(
                &mut cmd_queue,
                &reporting_queue,
                &stop_signal,
                mockmode,
                &addr,
            );
            let mut usrp = match usrp {
                Ok(device) => device,
                Err(err) => {
                    tracing::error!(
                        "Failed to initialize USRP: {}! Can't operate without a functional device; Exiting.",
                        err
                    );
                    std::process::exit(-1);
                }
            };

            loop {
                if stop_signal.load(Ordering::Relaxed) {
                    break;
                }

                if let Ok(cmd) = cmd_queue.try_recv() {
                    tracing::trace!("Execution command received in worker!");

                    match dispatch_command(
                        &mut usrp,
                        cmd,
                        reporting_queue.clone(),
                        stop_signal.clone(),
                    ) {
                        CommandResult::Success => {}
                        CommandResult::Reset => {
                            tracing::info!("Resetting USRP...");
                            break; // Break to restart initialization
                        }
                        CommandResult::Error(e) => {
                            tracing::error!("USRP task failed with error: {}", e);
                        }
                    }
                } else {
                    // Give some downtime so as to avoid busy waiting. Downtime only applies
                    // if nothing is in the queue.
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
            }

            // Inner loops handle USRP initialization and command dispatch. If they
            // break, either the thread restarts or should stop. Stopping is based
            // on the signalling variable:
            if stop_signal.load(Ordering::Relaxed) {
                break;
            }
        }

        tracing::info!("Exiting worker thread ...");
    })
}

fn initialize_usrp(
    cmd_queue: &mut mpsc::Receiver<Command>,
    reporting_queue: &broadcast::Sender<Update>,
    stop_signal: &Arc<AtomicBool>,
    mockmode: bool,
    addr: &UsrpAddress,
) -> Result<Usrp<Transmitter>, UsrpError> {
    let mut usrp = get_usrp(mockmode, addr)?;
    loop {
        if stop_signal.load(Ordering::Relaxed) {
            return Err(UsrpError::Interrupted);
        }

        if let Ok(cmd) = cmd_queue.try_recv() {
            match cmd {
                Command::Tune(config) => {
                    let progress = Update::Tuning(Tuning::new(config.parameters.clone(), None));
                    send_status_update(reporting_queue, &progress);
                    return tune_usrp(usrp, config);
                }
                Command::ReportSyncState(config) => {
                    report_sync_state(&usrp, config, reporting_queue.clone())?;
                }
                Command::Synchronize(config) => {
                    synchronize(&mut usrp, config, reporting_queue.clone())?;
                }
                unhandled_cmd => {
                    tracing::error!(
                        "USRP is not tuned yet, command {:?} not handled without tuning.",
                        unhandled_cmd
                    );
                }
            }
        } else {
            // Before initialization downtimes are less critical. Avoid busy-waiting.
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    }
}

/**
 * To allow handling all commands from the server through a single queue, we
 * grouped commands in an Enum. Here, we dispatch to the corresponding action.
 */
fn dispatch_command(
    usrp: &mut Usrp<Transmitter>,
    command: Command,
    reporting_queue: broadcast::Sender<Update>,
    stop_signal: Arc<AtomicBool>,
) -> CommandResult {
    match command {
        Command::Transmit(config) => {
            transmit(usrp, config, reporting_queue.clone(), stop_signal.clone())
                .map_or_else(CommandResult::Error, |_| CommandResult::Success)
        }
        Command::Tune(config) => retune(usrp, config, reporting_queue.clone())
            .map_or_else(CommandResult::Error, |_| CommandResult::Success),
        Command::Synchronize(config) => synchronize(usrp, config, reporting_queue.clone())
            .map_or_else(CommandResult::Error, |_| CommandResult::Success),
        Command::ReportSyncState(config) => report_sync_state(usrp, config, reporting_queue)
            .map_or_else(CommandResult::Error, |_| CommandResult::Success),
        Command::Reset => CommandResult::Reset,
    }
}

/**
 * Await time closer to the specified start of a transmission.
 * Upon returning, specifies how many seconds in the future the transmission lies.
 */
fn await_tx_start(usrp: &Usrp<Transmitter>, start_time: u64) -> Result<i64, UsrpError> {
    let mut usrp_time = usrp.get_time_now()?;
    let mut seconds_in_future = start_time as i64 - usrp_time.full_secs;

    tracing::info!("Transmission starts in {} seconds", seconds_in_future);

    // If the transmission is far in the future, we sleep
    if seconds_in_future > 2 {
        let sleep_time = seconds_in_future - 2;
        tracing::info!("That's far in the future. Sleeping for {sleep_time}");
        std::thread::sleep(Duration::from_secs(sleep_time as u64));

        usrp_time = usrp.get_time_now()?;
        seconds_in_future = start_time as i64 - usrp_time.full_secs;
    }

    tracing::info!(
        "Awaited a close enough instance in time to start transmission.
        - Current time....: {:?}
        - USRP time.......: {:?}
        - Seconds until tx: {}",
        SystemTime::now(),
        usrp_time,
        seconds_in_future
    );
    Ok(seconds_in_future)
}

/**
 * Perform a transmission from an IQ sample file.
 */
fn transmit(
    usrp: &Usrp<Transmitter>,
    config: TransmissionConfig,
    reporting_queue: broadcast::Sender<Update>,
    stop_signal: Arc<AtomicBool>,
) -> Result<(), UsrpError> {
    tracing::trace!(
        "Starting USRP transmission from file {} at time: {}",
        config.sample_file,
        config.start_time.unwrap_or(0),
    );

    // Calculate a timeout that is in the future
    let timeout = config.start_time.and_then(|start_time| {
        let seconds_in_future = await_tx_start(usrp, start_time).ok()?;
        (seconds_in_future > 0).then_some(seconds_in_future as f64 + 0.1)
    });

    let mut tx_metadata = TxMetadata {
        start_of_burst: true,
        end_of_burst: false,
        start_time: config.start_time,
        timeout,
    };

    // Memory mapped files for the win -- that is blazing
    let infile = File::open(config.sample_file)?;
    let mmap = unsafe { Mmap::map(&infile)? };

    let total_size = mmap.len();
    let num_chunks = (total_size + config.chunk_size - 1) / config.chunk_size; // round up
    let mut progress = Transmitting::new(num_chunks * config.num_reps);

    // make sure that updates are not sent too frequently to avoid
    // overloading the queue
    let min_spacing = Duration::from_millis(25);
    let mut last_update = SystemTime::now();

    // Iterate over the mmap in chunks of CHUNK_SIZE
    // and for all repetitions desired.
    for rep in 0..config.num_reps {
        // If we pause, this is a new burst.
        if config.pause_ms > 0 && rep > 0 {
            tx_metadata.start_of_burst = true;
            tx_metadata.end_of_burst = false;
        }

        for (i, chunk) in mmap.chunks(config.chunk_size).enumerate() {
            if stop_signal.load(Ordering::Relaxed) {
                break;
            }

            // Check whether this is the last chunk and rep
            let is_last_chunk = i + 1 == num_chunks;
            let is_last_rep = rep + 1 == config.num_reps;

            // If there is a break, we send multiple chunks and need to set end of burst
            // If not, this is continuous and should only be set at the end.
            tx_metadata.end_of_burst = if config.pause_ms == 0 {
                is_last_rep && is_last_chunk
            } else {
                is_last_chunk
            };

            if let Err(e) = usrp.send_from_buffer(chunk, tx_metadata.clone()) {
                let progress = progress.error(format!("Encountered error during send: {}", e));
                send_status_update(&reporting_queue, &progress.into());
                return Err(e);
            }

            // We only modify start_time for the first chunk in a
            // transmission. Afterwards, we just send continuously.
            tx_metadata.start_of_burst = false;
            tx_metadata.start_time = None;

            progress = progress.update(1);

            // Dont overload queue, only send update every 50 ish milliseconds
            if progress
                .last_update
                .duration_since(last_update)
                .unwrap_or(Duration::ZERO)
                >= min_spacing
            {
                send_status_update(&reporting_queue, &progress.clone().into());
                last_update = progress.last_update; // Update the last update time
            }
        }

        // Possibly sleep for a bit if desired
        if config.pause_ms > 0 {
            std::thread::sleep(std::time::Duration::from_millis(config.pause_ms as u64));
        }
    }

    // Mark completion
    let progress = progress.complete();
    send_status_update(&reporting_queue, &progress.into());

    tracing::trace!("Completed transmission.");

    Ok(())
}

/**
 * (Re-) tune the given usrp
 */
fn retune(
    usrp: &mut Usrp<Transmitter>,
    config: TuningConfig,
    reporting_queue: broadcast::Sender<Update>,
) -> Result<(), UsrpError> {
    check_addr(config.address, usrp.get_addr())?;

    tracing::trace!("Asking uhd_lib for a retune...");
    let progress = Update::Tuning(Tuning::new(
        config.parameters.clone(),
        Some(usrp.last_tuning_time()),
    ));
    send_status_update(&reporting_queue, &progress);
    usrp.try_tuning(config.parameters, config.out_of_date)
}

fn synchronize(
    usrp: &mut dyn AnyUsrp,
    config: SyncConfig,
    reporting_queue: broadcast::Sender<Update>,
) -> Result<(), UsrpError> {
    check_addr(config.address, usrp.get_addr())?;

    tracing::trace!("Triggering time synchronization of USRP...");
    let progress = Synchronizing::new();
    send_status_update(&reporting_queue, &Update::Synchronizing(progress.clone()));

    match config.sync_source {
        SyncSource::Pps => {
            match usrp.synchronize_pps(config.out_of_date) {
                Err(UsrpError::ForeignFunction(inner)) => {
                    // Handle ForeignFunction error. This occurs very likely due to missing external
                    // PPS/10MHz source. User probably misspecified the SyncSource.
                    tracing::error!(
                        "Failed to synchronize PPS: {}. Likely no external PPS/10MHz source present. \
                        Check connections or use a different SyncSource.",
                        inner
                    );
                }
                Err(e) => return Err(e), // Reraise any other errors
                Ok(()) => {}
            }
        }

        SyncSource::Local => {
            // Don't change this — propagates error as before
            usrp.synchronize_localhost(config.out_of_date)?;
        }
    }

    // After syncing, take an RTT-compensated measurement (midpoint method)
    let (usrp_now, rtt, mid) = usrp.get_usrp_rtt_stats()?;
    let offset_us = match usrp_now.duration_since(mid) {
        Ok(d) => d.as_micros() as i128,
        Err(e) => -(e.duration().as_micros() as i128),
    };

    tracing::info!(
        "Post-sync time check:
        Host time..: {}
        USRP time..: {}
        RTT........: {:.3} ms
        Offset.....: {:+.3} us",
        system_time_to_human_readable(mid),
        system_time_to_human_readable(usrp_now),
        rtt.as_millis(),
        offset_us
    );

    let progress = progress.finish();
    send_status_update(&reporting_queue, &Update::Synchronizing(progress));
    tracing::trace!("Time synchronization completed.");

    Ok(())
}

fn report_sync_state(
    usrp: &dyn AnyUsrp,
    config: SyncReportConfig,
    reporting_queue: broadcast::Sender<Update>,
) -> Result<(), UsrpError> {
    check_addr(config.address, usrp.get_addr())?;

    tracing::trace!(
        "Collecting synchronization statistics from {} reps...",
        config.n_repeats
    );

    let mut offsets = Vec::with_capacity(config.n_repeats);
    let mut rtts = Vec::with_capacity(config.n_repeats);

    for _ in 0..config.n_repeats {
        let time_before = SystemTime::now();
        let usrp_time = usrp.get_time_now()?;
        let time_after = SystemTime::now();

        let rtt = time_difference_ns(time_before, time_after);
        let half_trip = time_difference_ns(time_before, usrp_time.to_system_time());
        let offset = half_trip - rtt / 2.0;

        rtts.push(rtt);
        offsets.push(offset);
    }

    let (offset_sym_avg, offset_sym_std) = calculate_mean_and_stddev(&offsets);
    let (round_time_avg, round_time_std) = calculate_mean_and_stddev(&rtts);

    // Convert back to duration
    let offset_sym_avg = f64_to_duration(offset_sym_avg);
    let offset_sym_std = f64_to_duration(offset_sym_std);
    let round_time_avg = f64_to_duration(round_time_avg);
    let round_time_std = f64_to_duration(round_time_std);

    let local_time_now = SystemTime::now();
    let usrp_time_now = usrp.get_time_now()?.to_system_time();

    tracing::trace!("Finished round trip measurement");
    let progress = SyncReport {
        local_time_now,
        usrp_time_now,
        round_time_avg,
        round_time_std,
        offset_sym_avg,
        offset_sym_std,
        num_samples: config.n_repeats,
    };

    if let Ok(report) = serde_json::to_string_pretty(&progress.to_json()) {
        tracing::info!("Synchronization report generated: {}", report);
    }

    send_status_update(&reporting_queue, &Update::SyncReport(progress));

    Ok(())
}

/// Small helper to send status updates (and handle errors in transmission)
#[inline]
fn send_status_update(queue: &broadcast::Sender<Update>, progress: &Update) {
    if queue.receiver_count() == 0 {
        return;
    }

    if let Err(e) = queue.send(progress.clone()) {
        tracing::error!(
            "Couldn't broadcast status update. \
            This can only happen when no receivers exist. \
            Since we check for that, connection must have been closed just now.
            Error: {}",
            e
        );
    }
}

fn get_usrp(mockmode: bool, addr: &UsrpAddress) -> Result<Usrp<Uninitialized>, UsrpError> {
    tracing::info!("Instantiating USRP with address: {:?}", addr);

    let usrp = if mockmode {
        Usrp::dummy(addr)?
    } else {
        Usrp::new(addr)?
    };

    // Print host and USRP time at startup
    let host_now = SystemTime::now();
    if let Ok(ts) = usrp.get_time_now() {
        let usrp_now = ts.to_system_time();
        let diff_us = (time_difference_ns(usrp_now, host_now) / 1e3).round() as i64;
        tracing::info!(
            "Startup time check:\n\tHost: {}\n\tUSRP: {}\n\tΔ(host-usrp) = {} us",
            uhd_lib::util::system_time_to_human_readable(host_now),
            uhd_lib::util::system_time_to_human_readable(usrp_now),
            diff_us
        );
    }

    Ok(usrp)
}

fn tune_usrp(
    usrp: Usrp<Uninitialized>,
    config: TuningConfig,
) -> Result<Usrp<Transmitter>, UsrpError> {
    check_addr(config.address, usrp.get_addr())?;
    usrp.try_tuning(config.parameters)
}

/**
 * Some requests may allow to specifically address the USRP. Our Controller
 * holds a single fully specified device only, however, so we just check
 * for consistency with the currently specified address.
 */
fn check_addr(
    mut specified_addr: Option<UsrpAddress>,
    current_addr: UsrpAddress,
) -> Result<(), UsrpError> {
    let addr = specified_addr.get_or_insert(current_addr.clone());

    if *addr != current_addr {
        tracing::error!(
            "Only single device is supported, we already use {:?}",
            current_addr
        );
        return Err(UsrpError::DeviceAddressMismatch);
    }
    Ok(())
}

/**
 * Small statistics helpers to calculate mean and standard deviation from a slice
 */
fn calculate_mean_and_stddev(offsets: &[f64]) -> (f64, f64) {
    let n = offsets.len();
    let mean = offsets.iter().sum::<f64>() / n as f64;

    let variance: f64 = offsets
        .iter()
        .map(|&x| {
            let diff = x - mean;
            diff * diff
        })
        .sum::<f64>()
        / n as f64;

    let std_dev = variance.sqrt();

    (mean, std_dev)
}

fn time_difference_ns(start: SystemTime, end: SystemTime) -> f64 {
    match start.cmp(&end) {
        std::cmp::Ordering::Less => {
            let duration = end.duration_since(start).unwrap();
            duration.as_nanos() as f64
        }
        std::cmp::Ordering::Greater => {
            let duration = start.duration_since(end).unwrap();
            -(duration.as_nanos() as f64)
        }
        std::cmp::Ordering::Equal => 0.0, // They are equal
    }
}

fn f64_to_duration(nanos: f64) -> Duration {
    // Separate the integer and fractional parts
    let secs = nanos.abs() / 1_000_000_000.0;
    let nanosecs = (nanos.abs() % 1_000_000_000.0) as u32;

    // Create the Duration
    Duration::new(secs as u64, nanosecs)
}
