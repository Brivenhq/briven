use invariant_contract::{
    assertions::{evaluate, AssertionOutcome, Captures, Observation, ResponseBody},
    validation::{Assertion, Step},
};
use std::{future::Future, path::Path, time::Duration};
use tokio::time::{sleep_until, Instant};

use crate::{
    open_file, read_with,
    result::{Check, Rejection, Report, Status, StepResult},
    transport::{Failure, Origin, Transport, MAX_RESPONSE_BYTES},
    validate_bytes, MAX_CONTRACT_BYTES,
};

const REQUEST_LIMIT: Duration = Duration::from_secs(5);
const RUN_LIMIT: Duration = Duration::from_secs(30);

/// Use the same pre-open checks and bounded file read as validate.
pub async fn run_file(
    path: &Path,
    base: &str,
    transport: &mut impl Transport,
    cancel: impl Future<Output = ()>,
) -> Report {
    match read_with(path, open_file) {
        Ok(bytes) => run(&bytes, base, transport, cancel).await,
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
    let Some(origin) = Origin::parse(base) else {
        return rejected(Rejection::Origin);
    };
    let mut report = Report::invalid(Some(bytes), Rejection::Contract);
    report.contract_id = Some(contract.id().to_owned());
    report.status = Status::Passed;
    report.reason = None;
    let mut captures = Captures::new();
    tokio::pin!(cancel);

    for (index, step) in contract.steps().iter().enumerate() {
        let mut result = StepResult::skipped(step.id());
        if report.status == Status::Passed {
            let now = Instant::now();
            let request_end = now + REQUEST_LIMIT;
            // The limits bound waiting only. A response that wins this race is
            // always evaluated, so a deadline that passes during or after
            // evaluation never replaces an observed outcome. A deadline that
            // has already passed wins here, before a later step is sent. The
            // explicit check does not rely on an expired timer firing at once.
            let expired = now >= deadline;
            let response = tokio::select! {
                biased;
                _ = &mut cancel => Err(Failure::Cancelled),
                _ = std::future::ready(()), if expired => Err(Failure::Deadline),
                _ = sleep_until(deadline) => Err(Failure::Deadline),
                _ = sleep_until(request_end) => Err(Failure::Timeout),
                response = transport.send(origin,step) => response,
            };
            let outcome = response.and_then(|response| {
                if response.bytes.len() > MAX_RESPONSE_BYTES {
                    return Err(Failure::BodyLimit);
                }
                let observation = Observation {
                    status: response.status,
                    body: ResponseBody::from_bytes(&response.bytes),
                };
                check_step(step, &observation, &captures, &mut result);
                if result.status == Status::Passed
                    && needs_capture(step.id(), &contract.steps()[index + 1..])
                {
                    captures.record_passed_step(step.id(), &observation.body);
                }
                Ok(())
            });
            if let Err(failure) = outcome {
                result.status = Status::ExecutionError;
                result.reason = Some(failure.message());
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

fn needs_capture(id: &str, later: &[Step]) -> bool {
    later.iter().flat_map(Step::assertions).any(
        |assertion| matches!(assertion,Assertion::JsonEqualsCapture {from,..} if from.step == id),
    )
}

fn check_step(
    step: &Step,
    observation: &Observation,
    captures: &Captures,
    result: &mut StepResult,
) {
    result.status = Status::Passed;
    for assertion in step.assertions() {
        let reason = match evaluate(assertion, observation, captures) {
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
