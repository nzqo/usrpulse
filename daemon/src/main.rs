mod cli;
mod commands;
mod docs;
mod errors;
mod extractors;
mod state;
mod updates;
mod usrp_controller;
mod usrp_endpoints;

use crate::errors::AppError;
use crate::state::ApplicationState;
use crate::usrp_endpoints::{
    queue_retune_task, queue_sync_report_task, queue_sync_task, queue_transmission_task,
    reset_transmission_task_state, stream_task_status_updates,
};
use aide::{
    axum::routing::{get, post},
    axum::ApiRouter,
    openapi::OpenApi,
};
use axum::{response::Redirect, Extension};

use std::net::SocketAddr;
use std::sync::Arc;

/**
 * Handler to answer to requests that want to access non-existing resources.
 */
async fn not_found_handler() -> Result<String, AppError> {
    Err(AppError::NotFound)
}

#[tokio::main(flavor = "multi_thread")]
async fn main() {
    let cfg = cli::load_config().unwrap();

    println!("Webserver configuration {:#?}", cfg);

    // initialize tracing
    tracing_subscriber::fmt::fmt()
        .with_env_filter(&cfg.logfilter)
        .init();

    aide::gen::on_error(|error| {
        println!("{error}");
    });

    aide::gen::extract_schemas(true);
    let mut api = OpenApi::default();

    // Global application state
    let state = ApplicationState::new(cfg.clone());

    // build application routes
    let app = ApiRouter::new()
        .api_route("/", get(|| async { Redirect::permanent("/docs") }))
        .api_route("/tune", post(queue_retune_task))
        .api_route("/sync", post(queue_sync_task))
        .api_route("/sync_report", post(queue_sync_report_task))
        .api_route("/transmit", post(queue_transmission_task))
        .api_route("/reset", post(reset_transmission_task_state))
        .api_route("/status", get(stream_task_status_updates))
        .with_state(state.clone())
        .nest_api_service("/docs", docs::docs_routes(state.clone()))
        .finish_api_with(&mut api, docs::api_docs)
        .layer(Extension(Arc::new(api)))
        .fallback(not_found_handler);

    // run app with hyper, listening globally on port 3000
    let addr = SocketAddr::new(std::net::IpAddr::V4(cfg.address), cfg.port);
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();

    tracing::debug!("listening on {}", listener.local_addr().unwrap());

    axum::serve(listener, app).await.unwrap();
}
