use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use schemars::JsonSchema;
use serde::Serialize;
use thiserror::Error;

#[allow(dead_code)]
#[derive(Debug, Serialize, JsonSchema, Error)]
pub enum TransmissionTaskError {
    #[error("Dummy: {identifier}")]
    Dummy { identifier: String },
}

#[derive(Debug, Serialize, JsonSchema, Error)]
pub enum AppError {
    #[error("Generic error {0}")]
    Generic(String),

    #[error("Not Found")]
    NotFound,

    #[error("Bad json: {0}")]
    InvalidJson(String),
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        match self {
            AppError::Generic(message) => (StatusCode::IM_A_TEAPOT, message).into_response(),
            AppError::NotFound => (StatusCode::NOT_FOUND, self.to_string()).into_response(),
            AppError::InvalidJson(message) => (StatusCode::BAD_REQUEST, message).into_response(),
        }
    }
}
