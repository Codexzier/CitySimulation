//! HTTP-Routen.

use crate::server::web::StaticFiles;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{header, Method, Response, StatusCode};
use axum::Router;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub web: Arc<StaticFiles>,
}

pub fn router(state: AppState) -> Router {
    Router::new().fallback(fallback).with_state(state)
}

pub fn not_found() -> Response<Body> {
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from("Nicht gefunden"))
        .unwrap_or_default()
}

async fn fallback(State(st): State<AppState>, req: Request) -> Response<Body> {
    if req.method() == Method::GET || req.method() == Method::HEAD {
        if let Some(res) = st.web.serve(req.uri().path(), req.headers()).await {
            return res;
        }
    }
    not_found()
}
