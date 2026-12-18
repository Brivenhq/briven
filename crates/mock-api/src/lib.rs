//! Local demonstration API fixture for Briven.
//!
//! Each instance keeps fake, in-memory state and serves two scenarios:
//!
//! - **Invoice round trip.** One invoice per instance. `POST /invoices`
//!   replaces it and echoes it. `GET /invoices/demo` returns it, adding one
//!   minor unit in [`Mode::Regression`].
//! - **Idempotent payment.** `POST /payments` takes an `idempotency_key` in the
//!   JSON body (contract v1 cannot send headers). A replay of the most recent
//!   key with the same payload returns the original payment; the same key
//!   with a different payload is `409 Conflict`. In [`Mode::DuplicateReplay`]
//!   every POST creates a new payment with a new ID instead.
//!
//! Every mode uses HTTP 200 and the same JSON shape for successful requests.
//! Each mode breaks at most one scenario, so a contract fails only in the mode
//! that breaks what it checks. State is bounded: one invoice and one payment.
//!
//! The `stripe` modes serve a different, Stripe-shaped API instead; see
//! [`stripe`]. The `github` modes serve a GitHub-shaped one; see [`github`].
//! Neither shares routes or state with the two scenarios above.
//!
//! The binary `briven-mock` binds 127.0.0.1 and calls [`serve`]. Tests in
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

pub mod github;
pub mod stripe;
pub use github::GithubFault;
pub use stripe::StripeFault;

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

/// Which behavior the fixture exhibits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Both scenarios behave correctly.
    Healthy,
    /// Invoice retrieval returns one more minor unit than was created.
    Regression,
    /// Replaying a payment with the same idempotency key creates a second
    /// payment instead of returning the first.
    DuplicateReplay,
    /// The Stripe-shaped API of [`stripe`], with at most one fault.
    Stripe(StripeFault),
    /// The GitHub-shaped API of [`github`], with at most one fault.
    Github(GithubFault),
}

impl Mode {
    /// Parses the exact `--mode` value.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "healthy" => Some(Self::Healthy),
            "regression" => Some(Self::Regression),
            "duplicate-replay" => Some(Self::DuplicateReplay),
            "stripe" => Some(Self::Stripe(StripeFault::None)),
            "stripe-amount-drift" => Some(Self::Stripe(StripeFault::AmountDrift)),
            "stripe-replay-duplicates" => Some(Self::Stripe(StripeFault::ReplayDuplicates)),
            "stripe-page-overlap" => Some(Self::Stripe(StripeFault::PageOverlap)),
            "stripe-page-gap" => Some(Self::Stripe(StripeFault::PageGap)),
            "stripe-invoice-total-drift" => Some(Self::Stripe(StripeFault::InvoiceTotalDrift)),
            "github" => Some(Self::Github(GithubFault::None)),
            "github-title-drift" => Some(Self::Github(GithubFault::TitleDrift)),
            "github-label-duplicates" => Some(Self::Github(GithubFault::LabelDuplicates)),
            "github-comment-count-drift" => Some(Self::Github(GithubFault::CommentCountDrift)),
            "github-page-gap" => Some(Self::Github(GithubFault::PageGap)),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreatePayment {
    idempotency_key: String,
    amount_minor: i64,
    currency: String,
}

#[derive(Clone, Serialize)]
struct Payment {
    id: String,
    amount_minor: i64,
    currency: String,
}

#[derive(Default)]
struct Payments {
    /// Payments created so far; the next ID is `pay_<created + 1>`.
    created: u64,
    /// The most recent payment and the key and payload it was created with.
    last: Option<(String, Payment)>,
}

#[derive(Clone)]
struct Fixture {
    invoice: Arc<Mutex<Option<Invoice>>>,
    payments: Arc<Mutex<Payments>>,
    mode: Mode,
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
    if state.mode == Mode::Regression {
        invoice.amount_minor = invoice
            .amount_minor
            .checked_add(1)
            .ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
    }
    Ok(Json(invoice))
}

async fn pay(
    State(state): State<Fixture>,
    body: Result<Json<CreatePayment>, JsonRejection>,
) -> Result<Json<Payment>, StatusCode> {
    let Json(input) = body.map_err(|_| StatusCode::BAD_REQUEST)?;
    let mut payments = state
        .payments
        .lock()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if state.mode != Mode::DuplicateReplay {
        if let Some((key, payment)) = &payments.last {
            if *key == input.idempotency_key {
                let same = payment.amount_minor == input.amount_minor
                    && payment.currency == input.currency;
                return if same {
                    Ok(Json(payment.clone()))
                } else {
                    Err(StatusCode::CONFLICT)
                };
            }
        }
    }
    payments.created = payments
        .created
        .checked_add(1)
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    let payment = Payment {
        id: format!("pay_{}", payments.created),
        amount_minor: input.amount_minor,
        currency: input.currency,
    };
    payments.last = Some((input.idempotency_key, payment.clone()));
    Ok(Json(payment))
}

/// Serve the fixture on `listener` with fresh state until the server fails.
///
/// The caller chooses the address. The binary binds 127.0.0.1 only.
pub async fn serve(listener: tokio::net::TcpListener, mode: Mode) -> io::Result<()> {
    if let Mode::Stripe(fault) = mode {
        return axum::serve(listener, stripe::router(fault)).await;
    }
    if let Mode::Github(fault) = mode {
        return axum::serve(listener, github::router(fault)).await;
    }
    let app = Router::new()
        .route("/invoices", post(create))
        .route("/invoices/demo", get(retrieve))
        .route("/payments", post(pay))
        .layer(DefaultBodyLimit::max(65536))
        .with_state(Fixture {
            invoice: Arc::default(),
            payments: Arc::default(),
            mode,
        });
    axum::serve(listener, app).await
}
