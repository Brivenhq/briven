//! A Stripe-shaped fixture for the `contracts/stripe-test` pack.
//!
//! This is a small, fake, in-memory imitation of the few Stripe endpoints the
//! pack calls. Request and response shapes were written from memory of
//! Stripe's public API reference, without opening it; nothing here was
//! recorded from, or checked against, Stripe.
//! It exists so the pack can be run, and can be seen to fail, without a key
//! and without a network.
//!
//! Imitated behavior:
//!
//! - `Authorization: Bearer <key>` is required, and the key must look like a
//!   test-mode secret key (`sk_test_` or `rk_test_`). The key is compared by
//!   prefix only and is never stored, logged or echoed.
//! - `POST` bodies are `application/x-www-form-urlencoded`. Unknown parameters
//!   are a 400, as on Stripe.
//! - `Idempotency-Key` on a `POST` replays the stored response for the same
//!   parameters and adds `Idempotent-Replayed: true`; the same key with other
//!   parameters is a 400 `idempotency_error`.
//! - Lists are `{"object": "list", "data": [...], "has_more": ..., "url": ...}`,
//!   newest first, with `limit` (1 to 100, default 10) and `starting_after`.
//! - Every object has `"livemode": false`. Successful requests answer 200.
//!
//! Each [`StripeFault`] breaks exactly one behavior while keeping the HTTP
//! status and the JSON shape, so a contract fails only in the mode that breaks
//! what it checks. State is bounded: at most [`MAX_OBJECTS`] objects of each
//! kind and as many stored idempotency keys.

use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    Json, Router,
};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

/// Most objects of one kind, and most idempotency keys, an instance keeps.
pub const MAX_OBJECTS: usize = 512;
/// The fake creation time of the first object; each later object adds one.
const FIRST_CREATED: u64 = 1_750_000_000;
const DEFAULT_LIMIT: usize = 10;
const MAX_LIMIT: usize = 100;

/// The one behavior a Stripe-shaped instance breaks, if any.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StripeFault {
    /// Every imitated behavior is correct.
    None,
    /// Retrieving a payment intent returns one more minor unit than was created.
    AmountDrift,
    /// `Idempotency-Key` is ignored: a replay creates a second object.
    ReplayDuplicates,
    /// `starting_after` is treated as inclusive, so each later page starts
    /// with the last item of the page before it.
    PageOverlap,
    /// `starting_after` skips one item too many, so the item that should
    /// open each later page is on no page.
    PageGap,
    /// An invoice's `total`, `amount_due` and `amount_remaining` are one minor
    /// unit more than the sum of its lines.
    InvoiceTotalDrift,
}

/// A fixed, Stripe-shaped error. It never contains request data.
struct Failure {
    status: StatusCode,
    kind: &'static str,
    code: Option<&'static str>,
    message: &'static str,
}

impl Failure {
    fn invalid(code: &'static str, message: &'static str) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            kind: "invalid_request_error",
            code: Some(code),
            message,
        }
    }

    fn missing_resource() -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            kind: "invalid_request_error",
            code: Some("resource_missing"),
            message: "No such resource.",
        }
    }

    fn internal() -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            kind: "api_error",
            code: None,
            message: "The fixture failed.",
        }
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let mut error = json!({"type": self.kind, "message": self.message});
        if let Some(code) = self.code {
            error["code"] = json!(code);
        }
        (self.status, Json(json!({"error": error}))).into_response()
    }
}

/// Decoded `name=value` pairs. Each handler takes the parameters it knows;
/// whatever is left, other than `metadata[...]`, is an unknown parameter.
struct Params(Vec<(String, String)>);

impl Params {
    fn take(&mut self, name: &str) -> Option<String> {
        let index = self.0.iter().position(|(key, _)| key == name)?;
        Some(self.0.remove(index).1)
    }

    fn require(&mut self, name: &str) -> Result<String, Failure> {
        let missing = Failure::invalid("parameter_missing", "Missing required param.");
        self.take(name)
            .filter(|value| !value.is_empty())
            .ok_or(missing)
    }

    fn finish(self) -> Result<(), Failure> {
        let metadata = |name: &str| name.starts_with("metadata[") && name.ends_with(']');
        if self.0.iter().all(|(name, _)| metadata(name)) {
            Ok(())
        } else {
            Err(Failure::invalid(
                "parameter_unknown",
                "Received unknown parameter.",
            ))
        }
    }
}

#[derive(Default)]
struct Store {
    /// Objects created so far, of every kind. IDs and timestamps derive from it.
    serial: u64,
    payment_intents: Vec<Value>,
    customers: Vec<Value>,
    invoice_items: Vec<Value>,
    invoices: Vec<Value>,
    replays: Vec<Replay>,
}

/// A stored response for an `Idempotency-Key`.
struct Replay {
    key: String,
    request: String,
    body: Value,
}

impl Store {
    /// The next ID with `prefix`, and its fake creation time.
    fn next(&mut self, prefix: &str, kind: usize) -> Result<(String, u64), Failure> {
        if kind >= MAX_OBJECTS {
            let message = "The fixture holds no more objects; restart it.";
            return Err(Failure::invalid("resource_limit", message));
        }
        self.serial = self.serial.checked_add(1).ok_or_else(Failure::internal)?;
        Ok((
            format!("{prefix}_mock{:06}", self.serial),
            FIRST_CREATED + self.serial,
        ))
    }
}

#[derive(Clone)]
struct Fixture {
    store: Arc<Mutex<Store>>,
    fault: StripeFault,
}

/// The routes of the Stripe-shaped fixture, with fresh state.
pub(crate) fn router(fault: StripeFault) -> Router {
    Router::new()
        .fallback(handle)
        .layer(DefaultBodyLimit::max(65536))
        .with_state(Fixture {
            store: Arc::default(),
            fault,
        })
}

async fn handle(
    State(state): State<Fixture>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    match respond(&state, &method, &uri, &headers, &body) {
        Ok((body, replayed)) => {
            let mut response = Json(body).into_response();
            if replayed {
                let name = header::HeaderName::from_static("idempotent-replayed");
                response
                    .headers_mut()
                    .insert(name, HeaderValue::from_static("true"));
            }
            response
        }
        Err(failure) => failure.into_response(),
    }
}

/// The response body, and whether it is an idempotent replay.
fn respond(
    state: &Fixture,
    method: &Method,
    uri: &Uri,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<(Value, bool), Failure> {
    authorize(headers)?;
    let malformed = || Failure::invalid("parameter_invalid", "Malformed parameters.");
    let query = parse_pairs(uri.query().unwrap_or("")).ok_or_else(malformed)?;
    let form = match *method {
        Method::POST => form_body(headers, body)?,
        _ if body.is_empty() => Vec::new(),
        _ => return Err(malformed()),
    };
    let key = match headers.get("idempotency-key") {
        Some(value) if *method == Method::POST => {
            let key = value
                .to_str()
                .ok()
                .filter(|key| (1..=255).contains(&key.len()));
            Some(key.ok_or_else(malformed)?.to_owned())
        }
        _ => None,
    };
    let key = key.filter(|_| state.fault != StripeFault::ReplayDuplicates);
    let request = format!("{method} {} {query:?} {form:?}", uri.path());
    let mut store = state.store.lock().map_err(|_| Failure::internal())?;
    if let Some(stored) = key
        .as_ref()
        .and_then(|key| store.replays.iter().find(|r| r.key == *key))
    {
        if stored.request == request {
            return Ok((stored.body.clone(), true));
        }
        return Err(Failure {
            status: StatusCode::BAD_REQUEST,
            kind: "idempotency_error",
            code: None,
            message: "Keys for idempotent requests can only be used with the same parameters \
                      they were first used with.",
        });
    }
    let segments: Vec<&str> = uri.path().split('/').skip(1).collect();
    let body = route(
        &mut store,
        state.fault,
        method,
        &segments,
        Params(query),
        Params(form),
    )?;
    if let Some(key) = key {
        if store.replays.len() < MAX_OBJECTS {
            let body = body.clone();
            store.replays.push(Replay { key, request, body });
        }
    }
    Ok((body, false))
}

fn route(
    store: &mut Store,
    fault: StripeFault,
    method: &Method,
    segments: &[&str],
    query: Params,
    form: Params,
) -> Result<Value, Failure> {
    match (method.as_str(), segments) {
        ("POST", ["v1", "payment_intents"]) => {
            query.finish()?;
            create_payment_intent(store, form)
        }
        ("GET", ["v1", "payment_intents", id]) => {
            query.finish()?;
            let mut intent = find(&store.payment_intents, id)?.clone();
            if fault == StripeFault::AmountDrift {
                let amount = intent["amount"]
                    .as_i64()
                    .and_then(|amount| amount.checked_add(1));
                intent["amount"] = json!(amount.ok_or_else(Failure::internal)?);
            }
            Ok(intent)
        }
        ("POST", ["v1", "customers"]) => {
            query.finish()?;
            create_customer(store, form)
        }
        ("POST", ["v1", "invoiceitems"]) => {
            query.finish()?;
            create_invoice_item(store, form)
        }
        ("GET", ["v1", "invoiceitems"]) => {
            let mut query = query;
            let customer = query.take("customer");
            let wanted =
                |item: &&Value| customer.as_deref().is_none_or(|id| item["customer"] == id);
            let items: Vec<Value> = store
                .invoice_items
                .iter()
                .rev()
                .filter(wanted)
                .cloned()
                .collect();
            list(&items, query, fault, "/v1/invoiceitems".to_owned())
        }
        ("POST", ["v1", "invoices"]) => {
            query.finish()?;
            create_invoice(store, fault, form)
        }
        ("GET", ["v1", "invoices", id]) => {
            query.finish()?;
            let invoice = find(&store.invoices, id)?;
            Ok(invoice_view(invoice, &store.invoice_items, fault))
        }
        ("GET", ["v1", "invoices", id, "lines"]) => {
            find(&store.invoices, id)?;
            let lines = lines_of(id, &store.invoice_items);
            list(&lines, query, fault, format!("/v1/invoices/{id}/lines"))
        }
        _ => Err(Failure {
            status: StatusCode::NOT_FOUND,
            kind: "invalid_request_error",
            code: None,
            message: "Unrecognized request URL.",
        }),
    }
}

fn create_payment_intent(store: &mut Store, mut form: Params) -> Result<Value, Failure> {
    let amount = integer(&form.require("amount")?)?;
    let currency = currency(&form.require("currency")?)?;
    let description = form.take("description");
    form.finish()?;
    let (id, created) = store.next("pi", store.payment_intents.len())?;
    let intent = json!({
        "id": id,
        "object": "payment_intent",
        "amount": amount,
        "amount_capturable": 0,
        "amount_received": 0,
        "capture_method": "automatic",
        "client_secret": format!("{id}_secret_fixtureonly"),
        "confirmation_method": "automatic",
        "created": created,
        "currency": currency,
        "customer": null,
        "description": description,
        "livemode": false,
        "metadata": {},
        "payment_method": null,
        "payment_method_types": ["card"],
        "status": "requires_payment_method"
    });
    store.payment_intents.push(intent.clone());
    Ok(intent)
}

fn create_customer(store: &mut Store, mut form: Params) -> Result<Value, Failure> {
    let name = form.take("name");
    let email = form.take("email");
    let description = form.take("description");
    form.finish()?;
    let (id, created) = store.next("cus", store.customers.len())?;
    let customer = json!({
        "id": id,
        "object": "customer",
        "balance": 0,
        "created": created,
        "currency": null,
        "delinquent": false,
        "description": description,
        "email": email,
        "livemode": false,
        "metadata": {},
        "name": name
    });
    store.customers.push(customer.clone());
    Ok(customer)
}

fn create_invoice_item(store: &mut Store, mut form: Params) -> Result<Value, Failure> {
    let customer = form.require("customer")?;
    let amount = integer(&form.require("amount")?)?;
    let currency = currency(&form.require("currency")?)?;
    let description = form.take("description");
    form.finish()?;
    find(&store.customers, &customer)?;
    let (id, created) = store.next("ii", store.invoice_items.len())?;
    let item = json!({
        "id": id,
        "object": "invoiceitem",
        "amount": amount,
        "currency": currency,
        "customer": customer,
        "date": created,
        "description": description,
        "discountable": true,
        "invoice": null,
        "livemode": false,
        "metadata": {},
        "proration": false,
        "quantity": 1
    });
    store.invoice_items.push(item.clone());
    Ok(item)
}

fn create_invoice(
    store: &mut Store,
    fault: StripeFault,
    mut form: Params,
) -> Result<Value, Failure> {
    let customer = form.require("customer")?;
    let include = match form.take("pending_invoice_items_behavior").as_deref() {
        Some("include") => true,
        Some("exclude") | None => false,
        Some(_) => return Err(Failure::invalid("parameter_invalid", "Invalid enum value.")),
    };
    let auto_advance = match form.take("auto_advance").as_deref() {
        Some("true") => true,
        Some("false") | None => false,
        Some(_) => return Err(Failure::invalid("parameter_invalid", "Invalid boolean.")),
    };
    let description = form.take("description");
    form.finish()?;
    find(&store.customers, &customer)?;
    let (id, created) = store.next("in", store.invoices.len())?;
    let pending =
        |item: &&mut Value| item["customer"] == customer.as_str() && item["invoice"].is_null();
    let mut currency = json!("usd");
    if include {
        for item in store.invoice_items.iter_mut().filter(pending) {
            item["invoice"] = json!(id);
            currency = item["currency"].clone();
        }
    }
    let invoice = json!({
        "id": id,
        "auto_advance": auto_advance,
        "created": created,
        "currency": currency,
        "customer": customer,
        "description": description
    });
    store.invoices.push(invoice.clone());
    Ok(invoice_view(&invoice, &store.invoice_items, fault))
}

/// An invoice as the API returns it: totals are derived from its lines.
fn invoice_view(invoice: &Value, items: &[Value], fault: StripeFault) -> Value {
    let id = invoice["id"].as_str().unwrap_or_default();
    let lines = lines_of(id, items);
    let subtotal: i64 = lines
        .iter()
        .filter_map(|line| line["amount"].as_i64())
        .sum();
    let total = match fault {
        StripeFault::InvoiceTotalDrift => subtotal.saturating_add(1),
        _ => subtotal,
    };
    let has_more = lines.len() > DEFAULT_LIMIT;
    let first: Vec<&Value> = lines.iter().take(DEFAULT_LIMIT).collect();
    json!({
        "id": id,
        "object": "invoice",
        "amount_due": total,
        "amount_paid": 0,
        "amount_remaining": total,
        "auto_advance": invoice["auto_advance"],
        "collection_method": "charge_automatically",
        "created": invoice["created"],
        "currency": invoice["currency"],
        "customer": invoice["customer"],
        "description": invoice["description"],
        "lines": {
            "object": "list",
            "data": first,
            "has_more": has_more,
            "url": format!("/v1/invoices/{id}/lines")
        },
        "livemode": false,
        "metadata": {},
        "status": "draft",
        "subtotal": subtotal,
        "total": total
    })
}

/// The line items of an invoice, newest first: one per attached invoice item.
fn lines_of(invoice: &str, items: &[Value]) -> Vec<Value> {
    let attached = items.iter().rev().filter(|item| item["invoice"] == invoice);
    let line = |item: &Value| {
        let suffix = item["id"]
            .as_str()
            .unwrap_or_default()
            .trim_start_matches("ii_");
        json!({
            "id": format!("il_{suffix}"),
            "object": "line_item",
            "amount": item["amount"],
            "currency": item["currency"],
            "description": item["description"],
            "invoice": invoice,
            "invoice_item": item["id"],
            "livemode": false,
            "quantity": 1
        })
    };
    attached.map(line).collect()
}

/// One page of `items`, which are already in list order.
fn list(
    items: &[Value],
    mut query: Params,
    fault: StripeFault,
    url: String,
) -> Result<Value, Failure> {
    let limit = match query.take("limit") {
        Some(raw) => {
            let limit = raw
                .parse::<usize>()
                .ok()
                .filter(|limit| (1..=MAX_LIMIT).contains(limit));
            limit.ok_or(Failure::invalid(
                "parameter_invalid_integer",
                "Invalid integer.",
            ))?
        }
        None => DEFAULT_LIMIT,
    };
    let start = match query.take("starting_after") {
        Some(cursor) => {
            let found = items.iter().position(|item| item["id"] == cursor.as_str());
            let index = found.ok_or_else(Failure::missing_resource)?;
            match fault {
                StripeFault::PageOverlap => index,
                StripeFault::PageGap => index + 2,
                _ => index + 1,
            }
        }
        None => 0,
    };
    query.finish()?;
    let rest = items.get(start..).unwrap_or(&[]);
    let data: Vec<&Value> = rest.iter().take(limit).collect();
    Ok(json!({"object": "list", "data": data, "has_more": rest.len() > limit, "url": url}))
}

fn find<'a>(objects: &'a [Value], id: &str) -> Result<&'a Value, Failure> {
    let found = objects.iter().find(|object| object["id"] == id);
    found.ok_or_else(Failure::missing_resource)
}

fn integer(raw: &str) -> Result<i64, Failure> {
    let amount = raw.parse::<i64>().ok().filter(|amount| *amount >= 1);
    amount.ok_or(Failure::invalid(
        "parameter_invalid_integer",
        "Invalid integer.",
    ))
}

fn currency(raw: &str) -> Result<String, Failure> {
    if raw.len() == 3 && raw.bytes().all(|b| b.is_ascii_alphabetic()) {
        Ok(raw.to_ascii_lowercase())
    } else {
        Err(Failure::invalid("parameter_invalid", "Invalid currency."))
    }
}

/// Requires a bearer credential shaped like a test-mode secret key. Only the
/// prefix is inspected; the value is not kept.
fn authorize(headers: &HeaderMap) -> Result<(), Failure> {
    let value = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok());
    let token = value.and_then(|value| value.strip_prefix("Bearer "));
    let test_key = |token: &&str| token.starts_with("sk_test_") || token.starts_with("rk_test_");
    match token.filter(test_key) {
        Some(_) => Ok(()),
        None => Err(Failure {
            status: StatusCode::UNAUTHORIZED,
            kind: "invalid_request_error",
            code: None,
            message: "Invalid API Key provided.",
        }),
    }
}

fn form_body(headers: &HeaderMap, body: &[u8]) -> Result<Vec<(String, String)>, Failure> {
    let malformed = || Failure::invalid("parameter_invalid", "Malformed parameters.");
    if body.is_empty() {
        return Ok(Vec::new());
    }
    let kind = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok());
    let kind = kind
        .and_then(|value| value.split(';').next())
        .map(str::trim);
    if kind != Some("application/x-www-form-urlencoded") {
        let message = "Invalid request: the POST content type must be \
                       application/x-www-form-urlencoded.";
        return Err(Failure::invalid("content_type_invalid", message));
    }
    let text = std::str::from_utf8(body).map_err(|_| malformed())?;
    parse_pairs(text).ok_or_else(malformed)
}

/// Splits `a=b&c=d` and percent-decodes both sides. `+` is a space.
pub(crate) fn parse_pairs(raw: &str) -> Option<Vec<(String, String)>> {
    let pairs = raw.split('&').filter(|pair| !pair.is_empty());
    let decoded = pairs.map(|pair| {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        Some((decode(name)?, decode(value)?))
    });
    decoded.collect()
}

fn decode(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while let Some(byte) = bytes.get(index) {
        match byte {
            b'+' => out.push(b' '),
            b'%' => {
                let digit = |offset: usize| char::from(*bytes.get(index + offset)?).to_digit(16);
                out.push(u8::try_from(digit(1)? * 16 + digit(2)?).ok()?);
                index += 2;
            }
            other => out.push(*other),
        }
        index += 1;
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_are_percent_decoded() {
        let pairs =
            parse_pairs("amount=2000&metadata%5Bnote%5D=caf%C3%A9+%26%20cr%C3%A8me&empty=&bare");
        let expected = [
            ("amount", "2000"),
            ("metadata[note]", "caf\u{e9} & cr\u{e8}me"),
            ("empty", ""),
            ("bare", ""),
        ];
        let expected: Vec<(String, String)> = expected
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        assert_eq!(pairs, Some(expected));
        assert_eq!(parse_pairs(""), Some(Vec::new()));
        for malformed in ["a=%", "a=%2", "a=%zz", "a=%ff"] {
            assert_eq!(parse_pairs(malformed), None, "{malformed}");
        }
    }

    #[test]
    fn only_test_mode_bearer_keys_are_authorized() {
        let with = |value: &str| {
            let mut headers = HeaderMap::new();
            headers.insert(header::AUTHORIZATION, value.parse().expect("header value"));
            authorize(&headers).is_ok()
        };
        assert!(with("Bearer sk_test_fixture"));
        assert!(with("Bearer rk_test_fixture"));
        for refused in [
            "sk_test_fixture",
            "Basic sk_test_fixture",
            "Bearer sk_live_fixture",
            "Bearer pk_test_fixture",
            "bearer sk_test_fixture",
            "Bearer ",
        ] {
            assert!(!with(refused), "{refused}");
        }
        assert!(authorize(&HeaderMap::new()).is_err());
    }
}
