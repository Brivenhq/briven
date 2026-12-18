//! Runs a validated contract against one destination.
//!
//! Nothing is sent, and no secret is read, until the whole contract, the
//! destination, the transport's ability to reach it and the name of the
//! secret's environment variable have been accepted. The checks run in that
//! order, and the secret is read last.
//!
//! A run confirms at most one host and one variable, so a host confirmed for
//! one contract can never be paired with a variable confirmed for another.
use briven_contract::{
    assertions::{
        evaluate_pages, evaluate_unfinished, AssertionOutcome, Captures, Observation, ResponseBody,
    },
    v2::{is_env_name, Cursor, Paginate},
    validation::Step,
    Contract, FORMAT_VERSION,
};
use serde_json::Value;
use std::{ffi::OsString, future::Future, path::Path, pin::Pin, time::Duration};
use tokio::time::{sleep_until, Instant};

use crate::{
    open_file, read_with,
    request::{self, Request},
    result::{Check, Rejection, Report, Status, StepResult},
    secret::{self, Secret},
    transport::{
        Destination, Failure, Host, Origin, Response, Transport, DEFAULT_ORIGIN, MAX_RESPONSE_BYTES,
    },
    validate_bytes, MAX_CONTRACT_BYTES,
};

const REQUEST_LIMIT: Duration = Duration::from_secs(5);
const RUN_LIMIT: Duration = Duration::from_secs(30);

/// The shortest time between the starts of two requests to a remote host:
/// at most four requests a second. Loopback runs are not paced.
pub const REMOTE_REQUEST_INTERVAL: Duration = Duration::from_millis(250);

/// What the caller permits a run to do. The default is a loopback run.
pub struct Options<'a> {
    /// `--base-url`: a literal loopback origin. For a `remote` contract it
    /// points the run at a local mock instead of the remote host.
    pub base_url: Option<&'a str>,
    /// `--allow-host`: the one host this run may reach. A `remote` contract
    /// reaches its host only if this is the host it declares.
    pub allow_host: Option<&'a str>,
    /// `--allow-env`: the one variable this run may read. The variable a
    /// contract's `auth` names is read only if this is its name.
    pub allow_env: Option<&'a str>,
    /// Reads one environment variable. It is called at most once, with the
    /// name in the contract's `auth`, after every other check has passed.
    pub env: &'a dyn Fn(&str) -> Option<OsString>,
}

impl<'a> Options<'a> {
    /// A loopback run at `base` that confirms no host and no variable, and
    /// reads no environment. A contract with `auth` is therefore refused.
    pub fn loopback(base: &'a str) -> Self {
        Self {
            base_url: Some(base),
            allow_host: None,
            allow_env: None,
            env: &no_environment,
        }
    }
}

fn no_environment(_: &str) -> Option<OsString> {
    None
}

/// Use the same pre-open checks and bounded file read as validate.
pub async fn run_file(
    path: &Path,
    base: &str,
    transport: &mut impl Transport,
    cancel: impl Future<Output = ()>,
) -> Report {
    run_file_with(path, &Options::loopback(base), transport, cancel).await
}

/// [`run_file`] with explicit [`Options`].
pub async fn run_file_with(
    path: &Path,
    options: &Options<'_>,
    transport: &mut impl Transport,
    cancel: impl Future<Output = ()>,
) -> Report {
    match read_with(path, open_file) {
        Ok(bytes) => run_with(&bytes, options, transport, cancel).await,
        Err(_) => Report::invalid(None, Rejection::Unreadable),
    }
}

/// The transport is never called until the entire input and origin are valid.
pub async fn run(
    bytes: &[u8],
    base: &str,
    transport: &mut impl Transport,
    cancel: impl Future<Output = ()>,
) -> Report {
    run_with(bytes, &Options::loopback(base), transport, cancel).await
}

/// [`run`] with explicit [`Options`]. The transport is never called, and the
/// environment is never read, until the contract, the destination, the
/// transport's reach and the variable's name are all accepted.
pub async fn run_with(
    bytes: &[u8],
    options: &Options<'_>,
    transport: &mut impl Transport,
    cancel: impl Future<Output = ()>,
) -> Report {
    let start = Instant::now();
    let deadline = start + RUN_LIMIT;
    if bytes.len() > MAX_CONTRACT_BYTES {
        return Report::invalid(None, Rejection::Contract);
    }
    let rejected = |rejection| {
        let mut report = Report::invalid(Some(bytes), rejection);
        report.duration_ms = start.elapsed().as_millis();
        report
    };
    let Ok(contract) = validate_bytes(bytes) else {
        return rejected(Rejection::Contract);
    };
    let destination = match destination(&contract, options, transport.remote_ready()) {
        Ok(destination) => destination,
        Err(rejection) => return rejected(rejection),
    };
    if let Err(rejection) = confirm_env(&contract, options) {
        return rejected(rejection);
    }
    let host = contract.remote_host();
    let secret = contract
        .auth()
        .map(|auth| secret::resolve(auth, host, options.env));
    let secret = match secret.transpose() {
        Ok(secret) => secret,
        Err(rejection) => return rejected(rejection),
    };
    let mut report = Report::invalid(Some(bytes), Rejection::Contract);
    report.contract_id = Some(contract.id().to_owned());
    report.status = Status::Passed;
    report.reason = None;
    if let Destination::Remote(host) = &destination {
        report.environment = "remote";
        report.host = Some(host.as_str().to_owned());
    }
    let run = Run {
        contract: &contract,
        destination: &destination,
        secret: secret.as_ref(),
        deadline,
    };
    let mut pacer = Pacer::new(&destination);
    let mut captures = Captures::new();
    tokio::pin!(cancel);

    for (index, step) in contract.steps().iter().enumerate() {
        let mut result = StepResult::skipped(step.id());
        if report.status == Status::Passed {
            let now = Instant::now();
            // The limits bound waiting only. A response that wins the race in
            // `Run::send` is always evaluated, so a deadline that passes during
            // or after evaluation never replaces an observed outcome.
            let pages = run.pages(step, &captures, transport, &mut cancel, &mut pacer);
            match pages.await {
                Ok(pages) => {
                    check_step(step, &pages, &captures, &mut result);
                    result.pages = step.paginate().map(|_| pages.observed.len());
                    // A failed assertion is reported first. Otherwise a list
                    // that was not read to its end is never a pass.
                    if let (Status::Passed, Some(failure)) = (result.status, pages.incomplete) {
                        result.status = Status::ExecutionError;
                        result.reason = Some(failure.message());
                    }
                    let later = &contract.steps()[index + 1..];
                    if result.status == Status::Passed && needs_capture(step.id(), later) {
                        if let [only] = pages.observed.as_slice() {
                            captures.record_passed_step(step.id(), &only.body);
                        }
                    }
                }
                Err(failure) => {
                    result.status = Status::ExecutionError;
                    result.reason = Some(failure.message());
                }
            }
            result.duration_ms = now.elapsed().as_millis();
            report.status = result.status;
            report.reason = result.reason;
        }
        report.steps.push(result);
    }
    // A cancellation that arrives after the final response must not become a pass.
    if report.status == Status::Passed {
        tokio::select! {
            biased;
            _ = &mut cancel => {
                report.status = Status::ExecutionError;
                report.reason = Some(Failure::Cancelled.message());
            }
            _ = std::future::ready(()) => (),
        }
    }
    report.duration_ms = start.elapsed().as_millis();
    report
}

/// Decides where a run goes, or why it may not start.
///
/// | contract target | `--base-url` | `--allow-host` | result |
/// | --- | --- | --- | --- |
/// | `local-demo`, no `auth` | any | none | loopback |
/// | `local-demo`, `auth` | given | none | loopback |
/// | `local-demo`, `auth` | none | none | rejected |
/// | `local-demo` | any | given | rejected |
/// | `remote` | given | none | loopback mock |
/// | `remote` | given | given | rejected |
/// | `remote` | none | the declared host | remote |
/// | `remote` | none | anything else | rejected |
///
/// A contract that sends a secret never goes to the default origin: whatever
/// listens on that port would receive the secret without having been named.
fn destination(
    contract: &Contract,
    options: &Options<'_>,
    remote_ready: bool,
) -> Result<Destination, Rejection> {
    let confirmed = match options.allow_host {
        Some(raw) => Some(Host::parse(raw).ok_or(Rejection::AllowHost)?),
        None => None,
    };
    let loopback = |base: &str| {
        let origin = Origin::parse(base).ok_or(Rejection::Origin)?;
        Ok(Destination::Loopback(origin))
    };
    match (contract.remote_host(), options.base_url) {
        (None, _) if confirmed.is_some() => Err(Rejection::HostNotDeclared),
        (None, None) if contract.auth().is_some() => Err(Rejection::OriginNotConfirmed),
        (None, base) => loopback(base.unwrap_or(DEFAULT_ORIGIN)),
        (Some(_), Some(_)) if confirmed.is_some() => Err(Rejection::Destination),
        (Some(_), Some(base)) => loopback(base),
        (Some(declared), None) => {
            let host = confirmed.filter(|host| host.as_str() == declared);
            let host = host.ok_or(Rejection::HostNotConfirmed)?;
            if !remote_ready {
                return Err(Rejection::RemoteUnavailable);
            }
            Ok(Destination::Remote(host))
        }
    }
}

/// Decides whether the run may read the variable its contract names.
///
/// The contract chooses the name, so the caller confirms it, exactly as it
/// confirms the host. Otherwise a contract could have a run read any variable
/// of the caller's environment and send its value to the host it declares.
/// The rule is the same for a loopback mock: no variable is read unnamed.
fn confirm_env(contract: &Contract, options: &Options<'_>) -> Result<(), Rejection> {
    if options.allow_env.is_some_and(|name| !is_env_name(name)) {
        return Err(Rejection::AllowEnv);
    }
    match contract.auth() {
        Some(auth) if options.allow_env != Some(auth.env()) => Err(Rejection::SecretNotConfirmed),
        _ => Ok(()),
    }
}

/// Spaces out requests to a remote host. Loopback runs have no interval, so
/// they are never delayed.
struct Pacer {
    interval: Option<Duration>,
    last_start: Option<Instant>,
}

impl Pacer {
    fn new(destination: &Destination) -> Self {
        let remote = matches!(destination, Destination::Remote(_));
        Self {
            interval: remote.then_some(REMOTE_REQUEST_INTERVAL),
            last_start: None,
        }
    }

    /// When the next request may start, if it has to wait at all.
    fn ready_at(&self) -> Option<Instant> {
        Some(self.last_start? + self.interval?)
    }
}

/// The responses one step received, in order.
struct Pages {
    observed: Vec<Observation>,
    /// Why a paginated step stopped before the end of its list.
    incomplete: Option<Failure>,
}

/// What every request of a run shares.
struct Run<'a> {
    contract: &'a Contract,
    destination: &'a Destination,
    secret: Option<&'a Secret>,
    deadline: Instant,
}

impl Run<'_> {
    /// Sends the step's request and, for a paginated step, follows the cursor
    /// until the list ends or `max_pages` responses have been read.
    ///
    /// A page that cannot be fetched after an earlier one was read does not
    /// discard what was read: the pages are returned with the failure, so
    /// their assertions are still evaluated.
    async fn pages<C: Future<Output = ()>>(
        &self,
        step: &Step,
        captures: &Captures,
        transport: &mut impl Transport,
        cancel: &mut Pin<&mut C>,
        pacer: &mut Pacer,
    ) -> Result<Pages, Failure> {
        let mut observed = Vec::new();
        // Numbered pages start at 1, and the first request already says so.
        let mut cursor: Option<String> = match step.paginate().map(Paginate::cursor) {
            Some(Cursor::PageNumber { .. }) => Some(String::from("1")),
            _ => None,
        };
        loop {
            let page = self.page(step, captures, cursor.as_deref(), transport, cancel, pacer);
            let page = match page.await {
                Ok(page) => page,
                Err(failure) if observed.is_empty() => return Err(failure),
                Err(failure) => {
                    return Ok(Pages {
                        observed,
                        incomplete: Some(failure),
                    })
                }
            };
            let number = observed.len() + 1;
            let next = step
                .paginate()
                .map(|paginate| (paginate, next_page(paginate, &page, number)));
            observed.push(page);
            let incomplete = match next {
                Some((paginate, Next::Cursor(value))) => {
                    if observed.len() < usize::from(paginate.max_pages()) {
                        cursor = Some(value);
                        continue;
                    }
                    Some(Failure::PageLimit)
                }
                Some((_, Next::Unavailable)) => Some(Failure::Cursor),
                Some((_, Next::Done)) | None => None,
            };
            return Ok(Pages {
                observed,
                incomplete,
            });
        }
    }

    /// Builds and sends one request of `step` and reads its response.
    async fn page<C: Future<Output = ()>>(
        &self,
        step: &Step,
        captures: &Captures,
        cursor: Option<&str>,
        transport: &mut impl Transport,
        cancel: &mut Pin<&mut C>,
        pacer: &mut Pacer,
    ) -> Result<Observation, Failure> {
        let request = if self.contract.version() == FORMAT_VERSION {
            None
        } else {
            Some(request::build(step, captures, self.secret, cursor)?)
        };
        let response = self.send(step, request.as_ref(), transport, cancel, pacer);
        let response = response.await?;
        if response.bytes.len() > MAX_RESPONSE_BYTES {
            return Err(Failure::BodyLimit);
        }
        Ok(Observation {
            status: response.status,
            body: ResponseBody::from_bytes(&response.bytes),
        })
    }

    /// One attempt, bounded by cancellation, the run deadline and the request
    /// limit. A v1 step goes to the transport as a step, exactly as in v0.1.
    async fn send<C: Future<Output = ()>>(
        &self,
        step: &Step,
        request: Option<&Request<'_>>,
        transport: &mut impl Transport,
        cancel: &mut Pin<&mut C>,
        pacer: &mut Pacer,
    ) -> Result<Response, Failure> {
        if let Some(ready_at) = pacer.ready_at() {
            let expired = Instant::now() >= self.deadline;
            tokio::select! {
                biased;
                _ = &mut *cancel => return Err(Failure::Cancelled),
                _ = std::future::ready(()), if expired => return Err(Failure::Deadline),
                _ = sleep_until(self.deadline) => return Err(Failure::Deadline),
                _ = sleep_until(ready_at) => (),
            }
        }
        let now = Instant::now();
        pacer.last_start = Some(now);
        let request_end = now + REQUEST_LIMIT;
        // A deadline that has already passed wins here, before a later step is
        // sent. The explicit check does not rely on an expired timer firing at
        // once.
        let expired = now >= self.deadline;
        let exchange = async {
            match (request, self.destination) {
                (Some(request), destination) => transport.send_request(destination, request).await,
                (None, Destination::Loopback(origin)) => transport.send(*origin, step).await,
                (None, Destination::Remote(_)) => Err(Failure::Protocol),
            }
        };
        tokio::select! {
            biased;
            _ = &mut *cancel => Err(Failure::Cancelled),
            _ = std::future::ready(()), if expired => Err(Failure::Deadline),
            _ = sleep_until(self.deadline) => Err(Failure::Deadline),
            _ = sleep_until(request_end) => Err(Failure::Timeout),
            response = exchange => response,
        }
    }
}

/// What a page says about the page after it.
enum Next {
    /// The list ended with this page.
    Done,
    /// The cursor for the next page, or its page number.
    Cursor(String),
    /// The page does not say how to continue, so the list cannot be read to
    /// its end: the body is not JSON, `has_more` is not a boolean, `has_more`
    /// is true without a cursor, the last item of a page that is not empty
    /// has no cursor, the cursor is not a string or integer of at most
    /// 1024 bytes, or a numbered page has no array where its items should be.
    Unavailable,
}

/// What `page`, the `number`th page of its list counted from 1, says about
/// the page after it.
fn next_page(paginate: &Paginate, page: &Observation, number: usize) -> Next {
    let Some(body) = page.body.json() else {
        return Next::Unavailable;
    };
    let more = match paginate.has_more().map(|pointer| pointer.resolve(body)) {
        None => None,
        Some(Some(Value::Bool(more))) => Some(*more),
        Some(_) => return Next::Unavailable,
    };
    if more == Some(false) {
        return Next::Done;
    }
    // `owed`: the page has a last item, and that item is where the cursor is.
    let (found, owed) = match paginate.cursor() {
        Cursor::Pointer(pointer) => (pointer.resolve(body), false),
        Cursor::LastItem { items, key } => {
            let Some(items) = items.resolve(body).and_then(Value::as_array) else {
                return Next::Unavailable;
            };
            match items.last() {
                Some(last) => (key.resolve(last), true),
                None => (None, false),
            }
        }
        Cursor::PageNumber { items } => {
            let Some(items) = items.resolve(body).and_then(Value::as_array) else {
                return Next::Unavailable;
            };
            // An empty page ends a numbered list, unless the page itself
            // said that there is more. `max_pages` bounds either way.
            return if items.is_empty() && more != Some(true) {
                Next::Done
            } else {
                Next::Cursor((number + 1).to_string())
            };
        }
    };
    let text = match found {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) if number.is_u64() || number.is_i64() => number.to_string(),
        Some(Value::Null) | None => String::new(),
        Some(_) => return Next::Unavailable,
    };
    if text.is_empty() {
        // No cursor ends the list, unless the page said there is more or its
        // last item should have carried one. An empty page ends a list; a
        // page with items and no cursor does not.
        return if owed || more == Some(true) {
            Next::Unavailable
        } else {
            Next::Done
        };
    }
    request::usable(text).map_or(Next::Unavailable, Next::Cursor)
}

fn needs_capture(id: &str, later: &[Step]) -> bool {
    later.iter().any(|step| step.reads_capture_of(id))
}

/// Evaluates every assertion of `step` over the pages it observed.
///
/// On a list that was not read to its end only a failure is a fact: one that
/// the pages not read could not undo. An assertion without such a failure is
/// left out of the result, not reported as passed.
fn check_step(step: &Step, pages: &Pages, captures: &Captures, result: &mut StepResult) {
    result.status = Status::Passed;
    let unfinished = pages.incomplete.is_some();
    for assertion in step.assertions() {
        let outcome = if unfinished {
            evaluate_unfinished(assertion, &pages.observed, captures)
        } else {
            evaluate_pages(assertion, &pages.observed, captures)
        };
        let reason = match outcome {
            AssertionOutcome::Passed if unfinished => continue,
            AssertionOutcome::Passed => None,
            AssertionOutcome::Failed(reason) => {
                result.status = Status::AssertionFailed;
                Some(reason.message())
            }
        };
        result.assertions.push(Check {
            operator: assertion.operator(),
            pointer: assertion.pointer().map(|p| p.as_str().to_owned()),
            outcome: if reason.is_some() { "failed" } else { "passed" },
            reason,
        });
    }
}
