use aide::operation::OperationIo;
use axum::{extract::FromRef, response::IntoResponse};
use axum_jsonschema::JsonSchemaRejection;
use axum_macros::FromRequest;
use serde::Serialize;
use serde_json::json;

use crate::errors::AppError;
use crate::state::{ApplicationState, CommandServerState};

#[derive(FromRequest, OperationIo)]
#[from_request(via(axum_jsonschema::Json), rejection(AppError))]
#[aide(
    input_with = "axum_jsonschema::Json<T>",
    output_with = "axum_jsonschema::Json<T>",
    json_schema
)]
pub struct Json<T>(pub T);

impl<T> IntoResponse for Json<T>
where
    T: Serialize,
{
    fn into_response(self) -> axum::response::Response {
        axum::Json(self.0).into_response()
    }
}

impl From<JsonSchemaRejection> for AppError {
    fn from(rejection: JsonSchemaRejection) -> Self {
        let error = match rejection {
            JsonSchemaRejection::Json(j) => j.to_string(),
            JsonSchemaRejection::Serde(_) => "invalid request".to_string(),
            JsonSchemaRejection::Schema(s) => json!({ "schema_validation": s }).to_string(),
        };

        Self::InvalidJson(error)
    }
}

/// Converts `ApplicationState` into `CommandServerState` to allow
/// extraction of sub-state in Axum handlers.
impl FromRef<ApplicationState> for CommandServerState {
    fn from_ref(app_state: &ApplicationState) -> CommandServerState {
        app_state.server_state.clone()
    }
}
