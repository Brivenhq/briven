//! Local demonstration API fixture for Invariant.
//!
//! One in-memory invoice per instance. `POST /invoices` replaces it and echoes
//! it. `GET /invoices/demo` returns it, adding one minor unit in regression
//! mode. Both modes use HTTP 200 and the same JSON shape.
//!
//! The binary `invariant-mock` binds 127.0.0.1 and calls [`serve`]. Tests in
//! other packages can call [`serve`] on their own loopback listener.

use axum::{
    extract::{rejection::JsonRejection, DefaultBodyLimit, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use std::io;
use std::sync::{Arc, Mutex};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    amount_minor: i64,
    currency: String,
}

#[derive(Clone, Serialize)]
struct Invoice {
    id: &'static str,
    amount_minor: i64,
    currency: String,
}

#[derive(Clone)]
struct Fixture {
    invoice: Arc<Mutex<Option<Invoice>>>,
    regression: bool,
}

async fn create(
    State(state): State<Fixture>,
    body: Result<Json<Create>, JsonRejection>,
) -> Result<Json<Invoice>, StatusCode> {
    let Json(input) = body.map_err(|_| StatusCode::BAD_REQUEST)?;
    let invoice = Invoice {
        id: "demo",
        amount_minor: input.amount_minor,
        currency: input.currency,
    };
    *state
        .invoice
        .lock()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)? = Some(invoice.clone());
    Ok(Json(invoice))
}

async fn retrieve(State(state): State<Fixture>) -> Result<Json<Invoice>, StatusCode> {
    let mut invoice = state
        .invoice
        .lock()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .clone()
        .ok_or(StatusCode::NOT_FOUND)?;
    if state.regression {
        invoice.amount_minor = invoice
            .amount_minor
            .checked_add(1)
            .ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
    }
    Ok(Json(invoice))
}

/// Serve the fixture on `listener` with fresh state until the server fails.
///
/// The caller chooses the address. The binary binds 127.0.0.1 only.
pub async fn serve(listener: tokio::net::TcpListener, regression: bool) -> io::Result<()> {
    let app = Router::new()
        .route("/invoices", post(create))
        .route("/invoices/demo", get(retrieve))
        .layer(DefaultBodyLimit::max(65536))
        .with_state(Fixture {
            invoice: Arc::default(),
            regression,
        });
    axum::serve(listener, app).await
}
