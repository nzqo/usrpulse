use std::sync::Arc;

use crate::errors::AppError;
use crate::{extractors::Json, state::ApplicationState};
use aide::openapi::{OpenApi, Tag};
use aide::transform::TransformOpenApi;
use aide::{
    axum::{
        routing::{get, get_with},
        ApiRouter, IntoApiResponse,
    },
    redoc::Redoc,
    scalar::Scalar,
};
use axum::{response::IntoResponse, Extension};

pub fn api_docs(api: TransformOpenApi) -> TransformOpenApi {
    api.title("UHDaemon")
        .summary("Small webservice to remotely trigger USRP transmissions")
        .description(include_str!("../../README.md"))
        .tag(Tag {
            name: "UHDaemon".into(),
            description: Some("transmit radio!".into()),
            ..Default::default()
        })
        .default_response_with::<Json<AppError>, _>(|res| {
            res.example(AppError::Generic("Critical error happened!".to_string()))
        })
}

pub fn docs_routes(state: ApplicationState) -> ApiRouter {
    // We infer the return types for these routes
    // as an example.
    //
    // As a result, the `serve_redoc` route will
    // have the `text/html` content-type correctly set
    // with a 200 status.
    aide::gen::infer_responses(true);

    let router: ApiRouter = ApiRouter::new()
        .api_route(
            "/",
            get_with(
                Scalar::new("/docs/private/api.json")
                    .with_title("UHDaemon")
                    .axum_handler(),
                |op| op.description("This documentation page."),
            ),
        )
        .api_route(
            "/redoc",
            get_with(
                Redoc::new("/docs/private/api.json")
                    .with_title("UHDaemon")
                    .axum_handler(),
                |op| op.description("This documentation page."),
            ),
        )
        .route("/private/api.json", get(serve_docs))
        .with_state(state);

    // Afterwards we disable response inference because
    // it might be incorrect for other routes.
    aide::gen::infer_responses(false);

    router
}

async fn serve_docs(Extension(api): Extension<Arc<OpenApi>>) -> impl IntoApiResponse {
    let api = (*api).clone();
    Json(api).into_response()
}
