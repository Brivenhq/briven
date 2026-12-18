//! Run history: the results `briven run --history <dir>` saves, and the report
//! `briven history <dir>` builds from them.
//!
//! A saved file holds exactly the document `--format json` prints, so a
//! history folder stores nothing a result could not already hold: no response
//! data, no request data and no credential. Its name is built from the run's
//! start time and run id, which the runner generates; nothing a contract or a
//! response contains becomes part of a path.
//!
//! Reading treats the folder as untrusted input: a file may be cut short, be
//! something else entirely, or have been edited. Only a file with a name that
//! saving gives a result is opened, and it counts only if it is a complete
//! result document and its name is the name of the result it holds. Of what
//! such a file holds, a report repeats only contract and step ids that are
//! slugs, host names, timestamps, run ids, digests and the fixed words of the
//! result format. A reason or an operator that is not one of those fixed
//! words is shown as `unrecognized`, and pointers are never shown at all.
//!
//! Nothing here proves who wrote a file: whoever can write to the folder can
//! add, change or remove results, and a report cannot tell.
//!
//! A behavior change is a difference between two consecutive judged runs of
//! one contract in one environment. A run is judged when the API answered and
//! the answer was checked: `passed` or `assertion_failed`. A run that could
//! not be completed says nothing about the API's behavior, so it is listed
//! but never compared.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::hash::{DefaultHasher, Hasher};
use std::io::{self, Read, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use briven_runner::result::{vocabulary, Status};
use briven_runner::transport::Host;
use briven_runner::{
    holds_key_marker, is_network_or_device_path, is_slug, MAX_ASSERTIONS, MAX_STEPS,
};
use serde_json::{json, Value};

/// The largest file read as a saved result. A result is far smaller: it is
/// bounded by the 64 KiB contract it describes.
pub(crate) const MAX_ENTRY_BYTES: u64 = 1024 * 1024;
/// The most files one report reads. When a folder holds more results, those
/// with the newest time in their names are read and the rest are counted.
pub(crate) const MAX_FILES: usize = 10_000;
/// The most runs and changes the text report lists for one contract, and the
/// most changes and refused runs the Markdown report lists in all.
const SHOWN: usize = 20;

const LOCAL: &str = "local-demo";
const REMOTE: &str = "remote";
const UNRECOGNIZED_REASON: &str = "unrecognized reason";
const UNRECOGNIZED_OPERATOR: &str = "unrecognized";
const NOT_EVALUATED: &str = "not evaluated";

/// The history folder cannot be used. Operating-system detail is not kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Unusable;

/// A UTC time as results write it, in a form that orders correctly whatever
/// the number of fraction digits.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Moment {
    /// `YYYY-MM-DDTHH:MM:SS`, which orders as text.
    second: String,
    nanos: u32,
}

impl Moment {
    /// Parses `YYYY-MM-DDTHH:MM:SS`, an optional fraction of 1 to 9 digits,
    /// and `Z`. Nothing else is a result's `started_at`.
    fn parse(text: &str) -> Option<Self> {
        let rest = text.strip_suffix('Z')?;
        let (second, fraction) = match rest.split_once('.') {
            Some((second, fraction)) => (second, Some(fraction)),
            None => (rest, None),
        };
        let placed = |(index, byte): (usize, u8)| match index {
            4 | 7 => byte == b'-',
            10 => byte == b'T',
            13 | 16 => byte == b':',
            _ => byte.is_ascii_digit(),
        };
        if second.len() != 19 || !second.bytes().enumerate().all(placed) {
            return None;
        }
        let number = |from: usize| second[from..from + 2].parse::<u32>().ok();
        let (month, day) = (number(5)?, number(8)?);
        let (hour, minute, seconds) = (number(11)?, number(14)?, number(17)?);
        let in_range = (1..=12).contains(&month)
            && (1..=31).contains(&day)
            && hour < 24
            && minute < 60
            && seconds <= 60;
        if !in_range {
            return None;
        }
        let nanos = match fraction {
            None => 0,
            Some(digits) => {
                let length = u32::try_from(digits.len()).ok()?;
                if !(1..=9).contains(&length) || !digits.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                digits.parse::<u32>().ok()? * 10_u32.pow(9 - length)
            }
        };
        Some(Self {
            second: second.to_owned(),
            nanos,
        })
    }

    /// The time without `-` and `:`, with nine fraction digits. It is a valid
    /// file name everywhere and orders as text.
    fn compact(&self) -> String {
        let kept = |character: &char| character.is_ascii_digit() || *character == 'T';
        let second: String = self.second.chars().filter(kept).collect();
        format!("{second}.{:09}Z", self.nanos)
    }
}

fn is_lower_hex(byte: u8) -> bool {
    byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)
}

/// A UUID as the runner writes it: 8-4-4-4-12 lowercase hexadecimal digits.
fn is_run_id(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => is_lower_hex(byte),
        })
}

fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(is_lower_hex)
}

/// The file name of a saved result: its start time, then its run id. The run
/// id is new for every run, so two runs never share a name.
fn entry_name(started_at: &str, run_id: &str) -> Option<String> {
    let moment = Moment::parse(started_at)?;
    is_run_id(run_id).then(|| file_name(&moment, run_id))
}

fn file_name(moment: &Moment, run_id: &str) -> String {
    format!("{}-{run_id}.json", moment.compact())
}

/// The length of the time at the start of a result's file name.
const NAME_TIME_BYTES: usize = "20261218T030857.202975200Z".len();

/// Whether `name` has the form of the names [`entry_name`] gives: a time
/// without separators and with nine fraction digits, a run id and `.json`.
fn is_result_name(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".json") else {
        return false;
    };
    let Some((time, rest)) = stem.split_at_checked(NAME_TIME_BYTES) else {
        return false;
    };
    let is_time = time.bytes().enumerate().all(|(index, byte)| match index {
        8 => byte == b'T',
        15 => byte == b'.',
        25 => byte == b'Z',
        _ => byte.is_ascii_digit(),
    });
    is_time && rest.strip_prefix('-').is_some_and(is_run_id)
}

/// Creates the history folder if it does not exist yet, and checks that a
/// file can be created in it.
///
/// A path written as a network, device or verbatim path is refused before
/// the file system is touched, as it is for a contract path. The check
/// creates an empty file under a name that no reader looks at and removes it
/// again. Without it, a folder that exists and takes no file would be found
/// out only after the run, when its result cannot be kept.
pub(crate) fn prepare(dir: &Path) -> Result<(), Unusable> {
    if is_network_or_device_path(dir) {
        return Err(Unusable);
    }
    fs::create_dir_all(dir).map_err(|_| Unusable)?;
    if !dir.is_dir() {
        return Err(Unusable);
    }
    let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH);
    let nanos = since_epoch.map_or(0, |elapsed| elapsed.as_nanos());
    let check = dir.join(format!(".check-{}-{nanos}.tmp", std::process::id()));
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&check)
        .map_err(|_| Unusable)?;
    fs::remove_file(&check).map_err(|_| Unusable)
}

/// Saves one result document in `dir`.
///
/// `started_at` and `run_id` are the document's own fields and give the file
/// its name. The file appears under that name only when it is complete.
pub(crate) fn save(
    dir: &Path,
    started_at: &str,
    run_id: &str,
    document: &str,
) -> Result<(), Unusable> {
    let name = entry_name(started_at, run_id).ok_or(Unusable)?;
    save_with(dir, &name, |file| file.write_all(document.as_bytes()))
}

/// Writes a file under a temporary name that no reader looks at, then renames
/// it. A write that fails, or a process that stops half way, therefore never
/// leaves part of a result where a report would read it. The temporary file
/// is created new, so a temporary file that is already there is never
/// written through or removed. The rename would replace a file that already
/// has the final name; that name holds a run id, which is new for every run.
fn save_with(
    dir: &Path,
    name: &str,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> Result<(), Unusable> {
    let temporary = dir.join(format!(".{name}.tmp"));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|_| Unusable)?;
    let written = write(&mut file).and_then(|()| file.sync_all());
    drop(file);
    let saved = written.and_then(|()| fs::rename(&temporary, dir.join(name)));
    if saved.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    saved.map_err(|_| Unusable)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Check {
    operator: &'static str,
    /// A number that stands for the check's pointer, if it has one. It tells
    /// two checks with one operator apart. The pointer itself is contract
    /// text that a report never shows, so it is not kept.
    pointer: Option<u64>,
    failed: bool,
    reason: Option<&'static str>,
}

fn pointer_number(pointer: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    hasher.write(pointer.as_bytes());
    hasher.finish()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Step {
    id: String,
    status: Status,
    checks: Vec<Check>,
}

/// One saved result, reduced to what a report uses.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    moment: Moment,
    started_at: String,
    run_id: String,
    contract: Option<String>,
    sha256: Option<String>,
    environment: &'static str,
    host: Option<String>,
    status: Status,
    reason: Option<&'static str>,
    steps: Vec<Step>,
}

/// `null` or a string that `valid` accepts. Anything else is not a result.
fn optional(value: &Value, valid: impl Fn(&str) -> bool) -> Option<Option<String>> {
    match value {
        Value::Null => Some(None),
        Value::String(text) if valid(text) => Some(Some(text.clone())),
        _ => None,
    }
}

/// `null` or a string. A string is replaced by the fixed text it equals, or
/// by a fixed placeholder, so the file's own text is never kept.
fn fixed_reason(
    value: &Value,
    known: impl Fn(&str) -> Option<&'static str>,
) -> Option<Option<&'static str>> {
    match value {
        Value::Null => Some(None),
        Value::String(text) => Some(Some(known(text).unwrap_or(UNRECOGNIZED_REASON))),
        _ => None,
    }
}

fn parse_check(value: &Value) -> Option<Check> {
    let check = value.as_object()?;
    let operator = check.get("operator")?.as_str()?;
    let failed = match check.get("outcome")?.as_str()? {
        "passed" => false,
        "failed" => true,
        _ => return None,
    };
    let pointer = match check.get("pointer") {
        None => None,
        Some(Value::String(pointer)) => Some(pointer_number(pointer)),
        Some(_) => return None,
    };
    Some(Check {
        operator: vocabulary::operator(operator).unwrap_or(UNRECOGNIZED_OPERATOR),
        pointer,
        failed,
        reason: fixed_reason(check.get("reason")?, vocabulary::check_reason)?,
    })
}

/// Whether `id` may be repeated as the id of a contract or of a step: a slug
/// that holds no key marker. Contract format v2 refuses a key marker in every
/// identifier, and a file in a history folder can be written by anything, so
/// a report asks the same of what it repeats. A name shaped like a key or a
/// token is not shown, whatever wrote it.
fn is_shown_id(id: &str) -> bool {
    is_slug(id) && !holds_key_marker(id)
}

fn parse_step(value: &Value) -> Option<Step> {
    let step = value.as_object()?;
    let id = step.get("id")?.as_str().filter(|id| is_shown_id(id))?;
    let status = Status::parse(step.get("status")?.as_str()?)?;
    fixed_reason(step.get("reason")?, vocabulary::step_reason)?;
    let checks = step.get("assertions")?.as_array()?;
    if status == Status::Invalid || checks.len() > MAX_ASSERTIONS {
        return None;
    }
    Some(Step {
        id: id.to_owned(),
        status,
        checks: checks.iter().map(parse_check).collect::<Option<_>>()?,
    })
}

/// Reads one result document. Fields this reader does not use are ignored, as
/// the result format asks of its consumers; a field it uses must have the
/// type and the alphabet the format gives it, or the file is not a result.
fn parse_entry(bytes: &[u8]) -> Option<Entry> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let result = value.as_object()?;
    if result.get("schema_version")?.as_u64()? != 1 {
        return None;
    }
    let run_id = result.get("run_id")?.as_str().filter(|id| is_run_id(id))?;
    let started_at = result.get("started_at")?.as_str()?;
    let moment = Moment::parse(started_at)?;
    let status = Status::parse(result.get("status")?.as_str()?)?;
    let environment = match result.get("environment")?.as_str()? {
        LOCAL => LOCAL,
        REMOTE => REMOTE,
        _ => return None,
    };
    let host = match result.get("host") {
        Some(host) => Some(host.as_str().filter(|h| Host::parse(h).is_some())?),
        None => None,
    };
    let steps = result.get("steps")?.as_array()?;
    let steps: Vec<Step> = steps.iter().map(parse_step).collect::<Option<_>>()?;
    let distinct: HashSet<&str> = steps.iter().map(|step| step.id.as_str()).collect();
    let consistent = status != Status::Skipped
        && (environment == REMOTE) == host.is_some()
        && steps.len() <= MAX_STEPS
        && distinct.len() == steps.len();
    if !consistent {
        return None;
    }
    Some(Entry {
        moment,
        started_at: started_at.to_owned(),
        run_id: run_id.to_owned(),
        contract: optional(result.get("contract_id")?, is_shown_id)?,
        sha256: optional(result.get("contract_sha256")?, is_sha256)?,
        environment,
        host: host.map(str::to_owned),
        status,
        reason: fixed_reason(result.get("reason")?, vocabulary::run_reason)?,
        steps,
    })
}

/// What a history folder held.
#[derive(Debug)]
pub(crate) struct Stored {
    entries: Vec<Entry>,
    /// `*.json` files that are not used: the name is not one a result is
    /// saved under, the file is not a complete result, its name is not the
    /// name of the result it holds, or it repeats a run already read.
    skipped: usize,
    /// Files left unread because the folder holds more than the limit.
    unread: usize,
}

/// A name a report counts: `*.json`, not hidden. Temporary files start with
/// a dot and end in `.tmp`, so a result being written is never counted or
/// read.
fn is_candidate(name: &OsStr) -> bool {
    let bytes = name.as_encoded_bytes();
    !bytes.starts_with(b".") && bytes.ends_with(b".json")
}

fn read_entry(path: &Path) -> Option<Entry> {
    // A symbolic link or a folder is not followed or opened.
    if !fs::symlink_metadata(path).ok()?.file_type().is_file() {
        return None;
    }
    let file = File::open(path).ok()?;
    // What was opened is looked at again, in case the name was given to
    // something else in between: only an ordinary file of at most the limit
    // is read.
    let opened = file.metadata().ok()?;
    if !opened.is_file() || opened.len() > MAX_ENTRY_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_ENTRY_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if u64::try_from(bytes.len()).ok()? > MAX_ENTRY_BYTES {
        return None;
    }
    parse_entry(&bytes)
}

/// Reads the saved results in `dir`.
pub(crate) fn read(dir: &Path) -> Result<Stored, Unusable> {
    read_newest(dir, MAX_FILES)
}

fn read_newest(dir: &Path, limit: usize) -> Result<Stored, Unusable> {
    if is_network_or_device_path(dir) {
        return Err(Unusable);
    }
    let mut names: BTreeSet<String> = BTreeSet::new();
    let mut skipped = 0;
    let mut unread = 0;
    for item in fs::read_dir(dir).map_err(|_| Unusable)? {
        let name: OsString = item.map_err(|_| Unusable)?.file_name();
        if !is_candidate(&name) {
            continue;
        }
        // A file under any other name is counted and never opened, so it
        // cannot stand in for a result or take a result's place at the limit.
        let Some(name) = name.to_str().filter(|name| is_result_name(name)) else {
            skipped += 1;
            continue;
        };
        names.insert(name.to_owned());
        // Names start with the time, so the first name is the oldest.
        if names.len() > limit {
            names.pop_first();
            unread += 1;
        }
    }
    let mut stored = Stored {
        entries: Vec::new(),
        skipped,
        unread,
    };
    let mut seen = HashSet::new();
    for name in names {
        // The name must be the one this result is saved under, so a file
        // cannot claim another time or another run than the result in it.
        let named = |entry: &Entry| file_name(&entry.moment, &entry.run_id) == name;
        match read_entry(&dir.join(&name)) {
            Some(entry) if named(&entry) && seen.insert(entry.run_id.clone()) => {
                stored.entries.push(entry);
            }
            _ => stored.skipped += 1,
        }
    }
    Ok(stored)
}

/// Whether a run observed the API's behavior: it was answered and checked.
fn is_judged(status: Status) -> bool {
    matches!(status, Status::Passed | Status::AssertionFailed)
}

/// One assertion whose outcome or reason differs between two runs.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CheckChange {
    /// Position in the step's list of checks in the result, from 1. That is
    /// the assertion's position in the contract, except for a list that was
    /// not read to its end: its result lists only the failed checks.
    index: usize,
    operator: &'static str,
    /// Whether it failed in the earlier run; `None` if it was not evaluated.
    was_failed: Option<bool>,
    failed: bool,
    reason: Option<&'static str>,
    previous_reason: Option<&'static str>,
}

/// One step whose behavior differs between two runs.
#[derive(Debug, Clone, PartialEq, Eq)]
struct StepChange {
    id: String,
    /// The step's status in the earlier run; `None` if it was not evaluated
    /// there (skipped, or not part of that run).
    was: Option<Status>,
    now: Status,
    /// Whether the two runs list the same assertions for this step, so that
    /// they can be compared one by one.
    compared: bool,
    checks: Vec<CheckChange>,
}

/// A difference between two consecutive judged runs of one contract.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Change {
    at: String,
    run_id: String,
    previous_at: String,
    previous_run_id: String,
    from: Status,
    to: Status,
    /// The two runs were made with different contract bytes.
    contract_changed: bool,
    steps: Vec<StepChange>,
}

fn failing_checks(step: &Step) -> Vec<CheckChange> {
    let failed = step.checks.iter().enumerate().filter(|(_, c)| c.failed);
    failed
        .map(|(index, check)| CheckChange {
            index: index + 1,
            operator: check.operator,
            was_failed: None,
            failed: true,
            reason: check.reason,
            previous_reason: None,
        })
        .collect()
}

/// The assertions of a step that differ between two runs, if both runs list
/// the same assertions: the same operators at the same pointers, in the same
/// order. A result that lists only failed checks (a list that was not read to
/// its end) or a changed contract cannot be compared this way.
fn compare_checks(before: &Step, now: &Step) -> Option<Vec<CheckChange>> {
    let pairs = || before.checks.iter().zip(&now.checks);
    let same = before.checks.len() == now.checks.len()
        && pairs().all(|(a, b)| a.operator == b.operator && a.pointer == b.pointer);
    if !same {
        return None;
    }
    let differing = pairs()
        .enumerate()
        .filter(|(_, (a, b))| a.failed != b.failed || a.reason != b.reason);
    Some(
        differing
            .map(|(index, (a, b))| CheckChange {
                index: index + 1,
                operator: b.operator,
                was_failed: Some(a.failed),
                failed: b.failed,
                reason: b.reason,
                previous_reason: a.reason,
            })
            .collect(),
    )
}

fn compare_step(before: Option<&Step>, now: &Step) -> Option<StepChange> {
    let was = before.map(|step| step.status).filter(|s| is_judged(*s));
    let change = |compared, checks| StepChange {
        id: now.id.clone(),
        was,
        now: now.status,
        compared,
        checks,
    };
    match (before, was, now.status) {
        // It fails now and was not evaluated before: an earlier step failed
        // then, or the step is new.
        (_, None, Status::AssertionFailed) => Some(change(false, failing_checks(now))),
        (Some(before), Some(was), status) if is_judged(status) => {
            let checks = compare_checks(before, now);
            let compared = checks.is_some();
            let checks = checks.unwrap_or_default();
            // A step that fails in both runs with lists of checks that cannot
            // be compared may fail in another way now, so it is reported too.
            let unknown = !compared && status == Status::AssertionFailed;
            (was != status || unknown || !checks.is_empty()).then(|| change(compared, checks))
        }
        _ => None,
    }
}

/// What differs between two judged runs, or `None` if they behaved alike.
fn compare(earlier: &Entry, later: &Entry) -> Option<Change> {
    let before = |id: &str| earlier.steps.iter().find(|step| step.id == id);
    let steps: Vec<StepChange> = later
        .steps
        .iter()
        .filter_map(|now| compare_step(before(&now.id), now))
        .collect();
    (earlier.status != later.status || !steps.is_empty()).then(|| Change {
        at: later.started_at.clone(),
        run_id: later.run_id.clone(),
        previous_at: earlier.started_at.clone(),
        previous_run_id: earlier.run_id.clone(),
        from: earlier.status,
        to: later.status,
        contract_changed: earlier.sha256 != later.sha256,
        steps,
    })
}

/// A step that fails in a run, with the assertions that failed.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FailingStep {
    id: String,
    checks: Vec<CheckChange>,
}

/// The behavior a contract shows now, and since when.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Current {
    status: Status,
    /// Start of the first run of the unbroken series of judged runs with
    /// this status.
    since: String,
    /// Judged runs in that series.
    runs: usize,
    /// What fails in the latest judged run. Empty when it passed.
    failing: Vec<FailingStep>,
}

/// The runs of one contract in one environment, oldest first.
#[derive(Debug)]
struct Timeline {
    contract: String,
    environment: &'static str,
    host: Option<String>,
    runs: Vec<Entry>,
    current: Option<Current>,
    changes: Vec<Change>,
}

/// A result without a contract id: a run that was refused before it started.
#[derive(Debug)]
struct NotRun {
    entry: Entry,
    /// The contract with the same file hash, if exactly one is known.
    contract: Option<String>,
}

/// What `briven history` reports.
#[derive(Debug)]
pub(crate) struct Report {
    read: usize,
    skipped: usize,
    unread: usize,
    timelines: Vec<Timeline>,
    not_run: Vec<NotRun>,
}

fn current(runs: &[Entry]) -> Option<Current> {
    let mut judged = runs.iter().rev().filter(|run| is_judged(run.status));
    let latest = judged.next()?;
    let mut since = latest;
    let mut count = 1;
    for run in judged {
        if run.status != latest.status {
            break;
        }
        since = run;
        count += 1;
    }
    // The run's own status decides. A file that says `passed` for the run
    // and `assertion_failed` for one of its steps was not written by
    // `briven run`, and nothing of it is listed as failing.
    let failed = latest.status == Status::AssertionFailed;
    let failing = latest
        .steps
        .iter()
        .filter(|step| failed && step.status == Status::AssertionFailed);
    Some(Current {
        status: latest.status,
        since: since.started_at.clone(),
        runs: count,
        failing: failing
            .map(|step| FailingStep {
                id: step.id.clone(),
                checks: failing_checks(step),
            })
            .collect(),
    })
}

type TimelineKey = (String, &'static str, Option<String>);

/// Groups the saved results by contract and environment, orders each group
/// by time and compares consecutive judged runs.
pub(crate) fn analyze(stored: Stored) -> Report {
    let read = stored.entries.len();
    let mut grouped: BTreeMap<TimelineKey, Vec<Entry>> = BTreeMap::new();
    let mut unattributed = Vec::new();
    for entry in stored.entries {
        match entry.contract.clone() {
            Some(contract) => {
                let key = (contract, entry.environment, entry.host.clone());
                grouped.entry(key).or_default().push(entry);
            }
            None => unattributed.push(entry),
        }
    }
    let order = |a: &Entry, b: &Entry| (&a.moment, &a.run_id).cmp(&(&b.moment, &b.run_id));
    let mut owners: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut timelines = Vec::new();
    for ((contract, environment, host), mut runs) in grouped {
        runs.sort_by(order);
        for sha256 in runs.iter().filter_map(|run| run.sha256.clone()) {
            owners.entry(sha256).or_default().insert(contract.clone());
        }
        let judged: Vec<&Entry> = runs.iter().filter(|r| is_judged(r.status)).collect();
        let changes = judged
            .windows(2)
            .filter_map(|pair| compare(pair[0], pair[1]));
        timelines.push(Timeline {
            current: current(&runs),
            changes: changes.collect(),
            contract,
            environment,
            host,
            runs,
        });
    }
    unattributed.sort_by(order);
    let owner = |entry: &Entry| {
        let known = owners.get(entry.sha256.as_ref()?)?;
        (known.len() == 1).then(|| known.first().cloned()).flatten()
    };
    let not_run = unattributed
        .into_iter()
        .map(|entry| NotRun {
            contract: owner(&entry),
            entry,
        })
        .collect();
    Report {
        read,
        skipped: stored.skipped,
        unread: stored.unread,
        timelines,
        not_run,
    }
}

fn outcome(failed: bool) -> &'static str {
    if failed {
        "failed"
    } else {
        "passed"
    }
}

fn status_and_reason(status: Status, reason: Option<&'static str>) -> String {
    match reason {
        Some(reason) => format!("{} ({reason})", status.label()),
        None => status.label().to_owned(),
    }
}

fn check_line(check: &CheckChange) -> String {
    let was = check.was_failed.map_or(NOT_EVALUATED, outcome);
    let mut line = format!(
        "      assertion {} ({}): {was} -> {}",
        check.index,
        check.operator,
        outcome(check.failed)
    );
    match (check.reason, check.previous_reason) {
        (Some(reason), Some(previous)) if reason != previous => {
            line.push_str(&format!(" ({reason}; was: {previous})"));
        }
        (Some(reason), _) => line.push_str(&format!(" ({reason})")),
        (None, Some(previous)) => line.push_str(&format!(" (was: {previous})")),
        (None, None) => (),
    }
    line.push('\n');
    line
}

fn change_lines(change: &Change) -> String {
    let mut text = format!(
        "  changed at {}: {} -> {} (previous judged run {})",
        change.at,
        change.from.label(),
        change.to.label(),
        change.previous_at
    );
    if change.contract_changed {
        text.push_str("; the contract file differs between these runs");
    }
    text.push('\n');
    for step in &change.steps {
        let was = step.was.map_or(NOT_EVALUATED, Status::label);
        text.push_str(&format!(
            "    step {}: {was} -> {}\n",
            step.id,
            step.now.label()
        ));
        for check in &step.checks {
            text.push_str(&check_line(check));
        }
        if step.was.is_some() && !step.compared {
            text.push_str(
                "      assertions not compared: the two runs list different checks for this step\n",
            );
        }
    }
    text
}

fn timeline_lines(timeline: &Timeline) -> String {
    let place = match &timeline.host {
        Some(host) => format!("{}, {host}", timeline.environment),
        None => timeline.environment.to_owned(),
    };
    let mut text = format!(
        "\n{} ({place}): {} run(s)\n",
        timeline.contract,
        timeline.runs.len()
    );
    match &timeline.current {
        Some(current) => {
            text.push_str(&format!(
                "  now: {} since {} ({} judged run(s))\n",
                current.status.label(),
                current.since,
                current.runs
            ));
            for step in &current.failing {
                text.push_str(&format!("    failing step {}:\n", step.id));
                for check in &step.checks {
                    text.push_str(&format!(
                        "      assertion {} ({}): {}\n",
                        check.index,
                        check.operator,
                        check.reason.unwrap_or(UNRECOGNIZED_REASON)
                    ));
                }
            }
        }
        None => text.push_str("  now: no judged run\n"),
    }
    if let Some(latest) = timeline.runs.last().filter(|r| !is_judged(r.status)) {
        text.push_str(&format!(
            "  latest run was not judged: {} at {}\n",
            status_and_reason(latest.status, latest.reason),
            latest.started_at
        ));
    }
    if timeline.changes.is_empty() {
        text.push_str("  no behavior change between judged runs\n");
    }
    for change in timeline.changes.iter().rev().take(SHOWN) {
        text.push_str(&change_lines(change));
    }
    if timeline.changes.len() > SHOWN {
        let earlier = timeline.changes.len() - SHOWN;
        text.push_str(&format!("  ... and {earlier} earlier change(s)\n"));
    }
    text.push_str("  runs, newest first:\n");
    for run in timeline.runs.iter().rev().take(SHOWN) {
        text.push_str(&format!(
            "    {}  {}\n",
            run.started_at,
            status_and_reason(run.status, run.reason)
        ));
    }
    if timeline.runs.len() > SHOWN {
        let earlier = timeline.runs.len() - SHOWN;
        text.push_str(&format!("    ... and {earlier} earlier run(s)\n"));
    }
    text
}

fn run_json(run: &Entry) -> Value {
    json!({
        "run_id": run.run_id,
        "started_at": run.started_at,
        "status": run.status.label(),
        "reason": run.reason,
        "contract_sha256": run.sha256,
    })
}

fn failing_json(step: &FailingStep) -> Value {
    let check = |check: &CheckChange| {
        json!({
            "index": check.index,
            "operator": check.operator,
            "reason": check.reason,
        })
    };
    json!({
        "id": step.id,
        "assertions": step.checks.iter().map(check).collect::<Vec<_>>(),
    })
}

fn change_json(change: &Change) -> Value {
    let check = |check: &CheckChange| {
        json!({
            "index": check.index,
            "operator": check.operator,
            "from": check.was_failed.map_or(NOT_EVALUATED, outcome),
            "to": outcome(check.failed),
            "reason": check.reason,
            "previous_reason": check.previous_reason,
        })
    };
    let step = |step: &StepChange| {
        json!({
            "id": step.id,
            "from": step.was.map_or(NOT_EVALUATED, Status::label),
            "to": step.now.label(),
            "assertions_compared": step.compared,
            "assertions": step.checks.iter().map(check).collect::<Vec<_>>(),
        })
    };
    json!({
        "at": change.at,
        "run_id": change.run_id,
        "previous_at": change.previous_at,
        "previous_run_id": change.previous_run_id,
        "from": change.from.label(),
        "to": change.to.label(),
        "contract_changed": change.contract_changed,
        "steps": change.steps.iter().map(step).collect::<Vec<_>>(),
    })
}

/// A value inside a Markdown code span. Everything a report repeats from a
/// file is a slug, a host name, a timestamp or a fixed word, so it consists
/// of letters, digits and `-_.:`. Anything else is not repeated, which keeps
/// a value from closing the span or adding Markdown or HTML of its own.
fn code(text: &str) -> String {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-_.:".contains(&byte);
    if !text.is_empty() && text.bytes().all(plain) {
        format!("`{text}`")
    } else {
        format!("`{UNRECOGNIZED_OPERATOR}`")
    }
}

/// A status as Markdown, with its fixed reason when it has one.
fn status_markdown(status: Status, reason: Option<&'static str>) -> String {
    match reason {
        Some(reason) => format!("{} ({reason})", code(status.label())),
        None => code(status.label()),
    }
}

/// The contract of a timeline and where it ran, as Markdown.
fn subject_markdown(timeline: &Timeline) -> (String, String) {
    let place = match &timeline.host {
        Some(host) => format!("{}, {}", code(timeline.environment), code(host)),
        None => code(timeline.environment),
    };
    (code(&timeline.contract), place)
}

fn row_markdown(timeline: &Timeline) -> String {
    let (contract, place) = subject_markdown(timeline);
    let latest = timeline.runs.last();
    let latest = latest.map_or_else(String::new, |run| status_markdown(run.status, run.reason));
    let (now, since) = match &timeline.current {
        Some(current) => (code(current.status.label()), code(&current.since)),
        None => (String::from("no judged run"), String::new()),
    };
    format!(
        "| {contract} | {place} | {} | {latest} | {now} | {since} |\n",
        timeline.runs.len()
    )
}

/// One line for each assertion that fails in the latest judged run.
fn failing_markdown(timeline: &Timeline) -> Vec<String> {
    let (contract, place) = subject_markdown(timeline);
    let mut lines = Vec::new();
    let steps = timeline.current.iter().flat_map(|current| &current.failing);
    for step in steps {
        let step_id = code(&step.id);
        if step.checks.is_empty() {
            lines.push(format!("- {contract} ({place}), step {step_id}\n"));
        }
        for check in &step.checks {
            lines.push(format!(
                "- {contract} ({place}), step {step_id}, assertion {} ({}): {}\n",
                check.index,
                code(check.operator),
                check.reason.unwrap_or(UNRECOGNIZED_REASON)
            ));
        }
    }
    lines
}

fn change_markdown(timeline: &Timeline, change: &Change) -> String {
    let (contract, place) = subject_markdown(timeline);
    let mut text = format!(
        "- {contract} ({place}) at {}: {} -> {} (previous judged run {})",
        code(&change.at),
        code(change.from.label()),
        code(change.to.label()),
        code(&change.previous_at)
    );
    if change.contract_changed {
        text.push_str("; the contract file differs between these runs");
    }
    text.push('\n');
    for step in &change.steps {
        let was = step
            .was
            .map_or_else(|| NOT_EVALUATED.to_owned(), |status| code(status.label()));
        text.push_str(&format!(
            "  - step {}: {was} -> {}\n",
            code(&step.id),
            code(step.now.label())
        ));
        for check in &step.checks {
            let was = check.was_failed.map_or(NOT_EVALUATED, outcome);
            text.push_str(&format!(
                "    - assertion {} ({}): {was} -> {}",
                check.index,
                code(check.operator),
                outcome(check.failed)
            ));
            match (check.reason, check.previous_reason) {
                (Some(reason), Some(previous)) if reason != previous => {
                    text.push_str(&format!(" ({reason}; was: {previous})"));
                }
                (Some(reason), _) => text.push_str(&format!(" ({reason})")),
                (None, Some(previous)) => text.push_str(&format!(" (was: {previous})")),
                (None, None) => (),
            }
            text.push('\n');
        }
        if step.was.is_some() && !step.compared {
            text.push_str(
                "    - assertions not compared: the two runs list different checks for this step\n",
            );
        }
    }
    text
}

/// Adds a titled list of at most [`SHOWN`] items to a Markdown report.
fn list_markdown(text: &mut String, title: &str, items: &[String], rest: &str) {
    if items.is_empty() {
        return;
    }
    text.push_str(&format!("\n{title}\n\n"));
    for item in items.iter().take(SHOWN) {
        text.push_str(item);
    }
    if items.len() > SHOWN {
        text.push_str(&format!("- ... and {} {rest}\n", items.len() - SHOWN));
    }
}

impl Report {
    /// How many results the report is built from, and what was left out.
    fn counts(&self) -> String {
        let mut text = format!("{} result(s) read", self.read);
        if self.skipped > 0 {
            text.push_str(&format!(", {} file(s) skipped", self.skipped));
        }
        if self.unread > 0 {
            text.push_str(&format!(
                ", {} older file(s) not read (limit {MAX_FILES})",
                self.unread
            ));
        }
        text
    }

    /// The report as Markdown, short enough for a CI job summary: one table
    /// row for each contract, what fails now, and the newest behavior changes
    /// and refused runs. Its wording may change in any release.
    ///
    /// Every value taken from a file stands in a code span ([`code`]). The
    /// rest is fixed text of this program.
    pub(crate) fn markdown(&self) -> String {
        let mut text = format!("#### Run history\n\n{}.\n", self.counts());
        if !self.timelines.is_empty() {
            text.push_str(
                "\n| Contract | Environment | Runs | Latest run | Behavior now | Since |\n",
            );
            text.push_str("| --- | --- | --- | --- | --- | --- |\n");
        }
        for timeline in &self.timelines {
            text.push_str(&row_markdown(timeline));
        }
        let failing: Vec<String> = self.timelines.iter().flat_map(failing_markdown).collect();
        list_markdown(
            &mut text,
            "Failing now:",
            &failing,
            "more failing step(s) or assertion(s)",
        );

        let mut changes: Vec<(Option<Moment>, &Timeline, &Change)> = Vec::new();
        for timeline in &self.timelines {
            for change in &timeline.changes {
                changes.push((Moment::parse(&change.at), timeline, change));
            }
        }
        changes.sort_by(|a, b| (&b.0, &b.2.run_id).cmp(&(&a.0, &a.2.run_id)));
        let changes: Vec<String> = changes
            .iter()
            .map(|(_, timeline, change)| change_markdown(timeline, change))
            .collect();
        let title = "Behavior changes between judged runs, newest first:";
        list_markdown(&mut text, title, &changes, "earlier change(s)");
        if changes.is_empty() && !self.timelines.is_empty() {
            text.push_str("\nNo behavior change between judged runs.\n");
        }

        let refused = self.not_run.iter().rev().map(|refused| {
            let entry = &refused.entry;
            let mut line = format!(
                "- {}: {}",
                code(&entry.started_at),
                status_markdown(entry.status, entry.reason)
            );
            if let Some(contract) = &refused.contract {
                line.push_str(&format!(", same file as contract {}", code(contract)));
            }
            line.push('\n');
            line
        });
        let refused: Vec<String> = refused.collect();
        let title =
            "Results without a contract id (runs refused before they started), newest first:";
        list_markdown(&mut text, title, &refused, "earlier result(s)");
        text
    }

    /// The report for people. Its wording may change in any release.
    pub(crate) fn text(&self) -> String {
        let mut text = format!("history: {}\n", self.counts());
        for timeline in &self.timelines {
            text.push_str(&timeline_lines(timeline));
        }
        if !self.not_run.is_empty() {
            text.push_str(&format!(
                "\nnot run: {} result(s) without a contract id, newest first\n",
                self.not_run.len()
            ));
        }
        for refused in self.not_run.iter().rev().take(SHOWN) {
            let entry = &refused.entry;
            text.push_str(&format!(
                "  {}  {}",
                entry.started_at,
                status_and_reason(entry.status, entry.reason)
            ));
            if let Some(contract) = &refused.contract {
                text.push_str(&format!("  same file as contract {contract}"));
            }
            text.push('\n');
        }
        if self.not_run.len() > SHOWN {
            let earlier = self.not_run.len() - SHOWN;
            text.push_str(&format!("  ... and {earlier} earlier result(s)\n"));
        }
        text
    }

    /// The report as one JSON document, `history_version` 1.
    pub(crate) fn json(&self) -> String {
        let timeline = |timeline: &Timeline| {
            let mut value = json!({
                "contract_id": timeline.contract,
                "environment": timeline.environment,
                "current": timeline.current.as_ref().map(|current| json!({
                    "status": current.status.label(),
                    "since": current.since,
                    "runs": current.runs,
                    "failing": current.failing.iter().map(failing_json).collect::<Vec<_>>(),
                })),
                "changes": timeline.changes.iter().map(change_json).collect::<Vec<_>>(),
                "runs": timeline.runs.iter().map(run_json).collect::<Vec<_>>(),
            });
            if let Some(host) = &timeline.host {
                value["host"] = json!(host);
            }
            value
        };
        let not_run = |refused: &NotRun| {
            let mut value = run_json(&refused.entry);
            value["contract_id"] = json!(refused.contract);
            value
        };
        let report = json!({
            "history_version": 1,
            "results_read": self.read,
            "files_skipped": self.skipped,
            "files_not_read": self.unread,
            "contracts": self.timelines.iter().map(timeline).collect::<Vec<_>>(),
            "not_run": self.not_run.iter().map(not_run).collect::<Vec<_>>(),
        });
        report.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::path::PathBuf;

    const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const SHA_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    /// A folder of one test in the system's temporary directory; Cargo gives
    /// unit tests no directory of their own. It is removed when the test
    /// ends, also when the test fails.
    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    impl std::ops::Deref for Folder {
        type Target = Path;

        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl AsRef<Path> for Folder {
        fn as_ref(&self) -> &Path {
            &self.0
        }
    }

    fn folder(label: &str) -> Folder {
        let name = format!("briven-history-unit-{label}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("test folder");
        Folder(dir)
    }

    fn names_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .expect("listing")
            .map(|item| item.expect("item").file_name().into_string().expect("name"))
            .collect();
        names.sort();
        names
    }

    fn run_id(number: u32) -> String {
        format!("00000000-0000-4000-8000-{number:012x}")
    }

    fn check(operator: &str, reason: Option<&str>) -> Value {
        check_at(operator, "/planted-pointer", reason)
    }

    fn check_at(operator: &str, pointer: &str, reason: Option<&str>) -> Value {
        let outcome = if reason.is_some() { "failed" } else { "passed" };
        json!({"operator": operator, "pointer": pointer, "outcome": outcome, "reason": reason})
    }

    /// A check without a pointer, as a result lists `status_is`.
    fn bare(operator: &str, reason: Option<&str>) -> Value {
        let mut value = check(operator, reason);
        value.as_object_mut().expect("object").remove("pointer");
        value
    }

    fn step(id: &str, status: &str, checks: Vec<Value>) -> Value {
        json!({"id": id, "status": status, "duration_ms": 1, "assertions": checks,
               "reason": null})
    }

    /// A result document as the runner writes it.
    fn result(number: u32, started_at: &str, status: &str, steps: Vec<Value>) -> Value {
        json!({
            "schema_version": 1,
            "run_id": run_id(number),
            "contract_id": "invoice-roundtrip",
            "contract_sha256": SHA_A,
            "started_at": started_at,
            "runner_version": "0.1.0",
            "environment": "local-demo",
            "duration_ms": 3,
            "status": status,
            "reason": null,
            "steps": steps,
        })
    }

    const VALUE_DIFFERS: &str = "value differs from the expected value";

    /// A change made to a result document before it is read.
    type Edit<'a> = &'a dyn Fn(&mut Value);

    fn passing_steps() -> Vec<Value> {
        vec![
            step(
                "create",
                "passed",
                vec![check("status_is", None), check("json_equals", None)],
            ),
            step(
                "retrieve",
                "passed",
                vec![check("status_is", None), check("json_equals_capture", None)],
            ),
        ]
    }

    fn failing_steps() -> Vec<Value> {
        vec![
            step(
                "create",
                "passed",
                vec![check("status_is", None), check("json_equals", None)],
            ),
            step(
                "retrieve",
                "assertion_failed",
                vec![
                    check("status_is", None),
                    check("json_equals_capture", Some(VALUE_DIFFERS)),
                ],
            ),
        ]
    }

    fn passed(number: u32, started_at: &str) -> Value {
        result(number, started_at, "passed", passing_steps())
    }

    fn failed(number: u32, started_at: &str) -> Value {
        result(number, started_at, "assertion_failed", failing_steps())
    }

    fn errored(number: u32, started_at: &str) -> Value {
        let mut value = result(
            number,
            started_at,
            "execution_error",
            vec![
                step("create", "execution_error", vec![]),
                step("retrieve", "skipped", vec![]),
            ],
        );
        value["reason"] = json!("connection failed");
        value["steps"][0]["reason"] = json!("connection failed");
        value
    }

    fn refused(number: u32, started_at: &str, reason: &str, sha256: Option<&str>) -> Value {
        let mut value = result(number, started_at, "invalid", vec![]);
        value["contract_id"] = Value::Null;
        value["contract_sha256"] = json!(sha256);
        value["reason"] = json!(reason);
        value
    }

    fn entry(value: &Value) -> Entry {
        parse_entry(value.to_string().as_bytes()).expect("a result document")
    }

    fn report_of(values: &[Value]) -> Report {
        analyze(Stored {
            entries: values.iter().map(entry).collect(),
            skipped: 0,
            unread: 0,
        })
    }

    fn parsed(report: &Report) -> Value {
        serde_json::from_str(&report.json()).expect("the report is JSON")
    }

    /// `current.failing` of a contract whose latest judged run is [`failed`].
    fn failing_retrieve() -> Value {
        json!([{"id": "retrieve", "assertions": [
            {"index": 2, "operator": "json_equals_capture", "reason": VALUE_DIFFERS},
        ]}])
    }

    #[test]
    fn the_limits_are_the_documented_ones() {
        assert_eq!(MAX_ENTRY_BYTES, 1_048_576);
        assert_eq!(MAX_FILES, 10_000);
        assert_eq!(SHOWN, 20);
    }

    #[test]
    fn a_timestamp_is_parsed_strictly_and_orders_by_time_not_by_text() {
        let parse = |text: &str| Moment::parse(text).unwrap_or_else(|| panic!("{text}"));
        // As text, "22.8618643Z" sorts before "22Z"; in time it is later.
        let whole = parse("2026-12-16T23:42:22Z");
        let fraction = parse("2026-12-16T23:42:22.8618643Z");
        assert!("2026-12-16T23:42:22.8618643Z" < "2026-12-16T23:42:22Z");
        assert!(whole < fraction);
        assert!(parse("2026-12-16T23:42:22.9Z") > fraction);
        assert!(parse("2026-12-16T23:42:22.09Z") < parse("2026-12-16T23:42:22.1Z"));
        assert!(parse("2026-12-16T23:42:23Z") > parse("2026-12-16T23:42:22.999999999Z"));
        assert!(parse("2027-01-01T00:00:00Z") > parse("2026-12-31T23:59:60Z"));
        assert_eq!(parse("2026-12-16T23:42:22.5Z").nanos, 500_000_000);
        assert_eq!(parse("2026-12-16T23:42:22.000000001Z").nanos, 1);
        assert_eq!(
            fraction.compact(),
            "20261216T234222.861864300Z",
            "a file name without separators"
        );
        assert_eq!(whole.compact(), "20261216T234222.000000000Z");
        for bad in [
            "",
            "2026-12-16T23:42:22",
            "2026-12-16T23:42:22z",
            "2026-12-16 23:42:22Z",
            "2026-12-16T23:42:22+00:00",
            "2026-12-16T23:42:22.Z",
            "2026-12-16T23:42:22.1234567890Z",
            "2026-12-16T23:42:22.12a4Z",
            "2026-12-16T23:42:22.+5Z",
            "2026-12-16T23:42:22.-5Z",
            "2026-12-16T23:42:22. 5Z",
            "2026-12-16T23:42:22,5Z",
            "2026-13-16T23:42:22Z",
            "2026-00-16T23:42:22Z",
            "2026-12-32T23:42:22Z",
            "2026-12-00T23:42:22Z",
            "2026-12-16T24:42:22Z",
            "2026-12-16T23:60:22Z",
            "2026-12-16T23:42:61Z",
            "26-12-16T23:42:22Z",
            "2026-12-16T23:42:22Z ",
            " 2026-12-16T23:42:22Z",
            "2026-12-16T23:42:2\u{662}Z",
            "../../2026-12-16T23:42:22Z",
        ] {
            assert_eq!(Moment::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_file_name_holds_only_the_start_time_and_the_run_id() {
        let name = entry_name("2026-12-18T03:08:57.2029752Z", &run_id(7));
        let expected = "20261218T030857.202975200Z-00000000-0000-4000-8000-000000000007.json";
        assert_eq!(name.as_deref(), Some(expected));
        assert!(is_candidate(OsStr::new(expected)));
        assert!(is_result_name(expected));
        assert_eq!(expected.len(), NAME_TIME_BYTES + 1 + 36 + 5);
        // Nothing that is not a start time or a run id becomes part of a path.
        for (started_at, id) in [
            ("2026-12-18T03:08:57Z/../x", run_id(7)),
            ("../2026-12-18T03:08:57Z", run_id(7)),
            ("2026-12-18T03:08:57Z", String::from("../../etc/passwd")),
            (
                "2026-12-18T03:08:57Z",
                String::from("00000000-0000-4000-8000-00000000000G"),
            ),
            (
                "2026-12-18T03:08:57Z",
                String::from("00000000-0000-4000-8000-0000000000077"),
            ),
            (
                "2026-12-18T03:08:57Z",
                String::from("00000000_0000-4000-8000-000000000007"),
            ),
            (
                "2026-12-18T03:08:57Z",
                String::from("00000000-0000-4000-8000-00000000000A"),
            ),
            ("2026-12-18T03:08:57Z", String::new()),
            ("", run_id(7)),
        ] {
            assert_eq!(entry_name(started_at, &id), None, "{started_at:?} {id:?}");
        }
    }

    #[test]
    fn only_a_name_that_saving_gives_a_result_is_read() {
        let saved = "20261218T030857.202975200Z-00000000-0000-4000-8000-000000000007.json";
        assert!(is_result_name(saved));
        // One character of the name changed, added or removed.
        for name in [
            "20261218T030857.202975200Z-00000000-0000-4000-8000-000000000007.JSON",
            "20261218T030857.202975200Z-00000000-0000-4000-8000-000000000007.json.tmp",
            "20261218T030857.202975200Z-00000000-0000-4000-8000-000000000007",
            ".20261218T030857.202975200Z-00000000-0000-4000-8000-000000000007.json",
            "20261218T030857.202975200Z-00000000-0000-4000-8000-00000000000A.json",
            "20261218T030857.202975200Z-00000000-0000-4000-8000-0000000000077.json",
            "20261218T030857.202975200Z-00000000-0000-4000-8000-00000000007.json",
            "20261218T030857.202975200Z_00000000-0000-4000-8000-000000000007.json",
            "20261218T030857.202975200Z00000000-0000-4000-8000-000000000007.json",
            "20261218T030857.20297520Z-00000000-0000-4000-8000-000000000007.json",
            "20261218T030857.2029752000Z-00000000-0000-4000-8000-000000000007.json",
            "20261218T030857.202975200z-00000000-0000-4000-8000-000000000007.json",
            "20261218T030857,202975200Z-00000000-0000-4000-8000-000000000007.json",
            "20261218t030857.202975200Z-00000000-0000-4000-8000-000000000007.json",
            "2026121 T030857.202975200Z-00000000-0000-4000-8000-000000000007.json",
            "+0261218T030857.202975200Z-00000000-0000-4000-8000-000000000007.json",
            "2026-12-18T03:08:57.2029752Z-00000000-0000-4000-8000-000000000007.json",
            "2026121\u{662}T030857.202975200Z-00000000-0000-4000-8000-000000000007.json",
            "0.json",
            "z.json",
            "copy of 20261218T030857.202975200Z-00000000-0000-4000-8000-000000000007.json",
            "",
        ] {
            assert!(!is_result_name(name), "{name}");
        }
    }

    #[test]
    fn only_json_names_that_are_not_hidden_are_counted() {
        for name in ["a.json", "20261218T030857.202975200Z-x.json", "x.y.json"] {
            assert!(is_candidate(OsStr::new(name)), "{name}");
        }
        for name in [
            ".a.json",
            ".20261218T030857.202975200Z-x.json.tmp",
            "a.json.tmp",
            "a.JSON",
            "a.jsonl",
            "json",
            "notes.txt",
            ".json",
            "",
        ] {
            assert!(!is_candidate(OsStr::new(name)), "{name}");
        }
    }

    #[test]
    fn a_saved_result_is_read_back_and_a_failed_write_leaves_nothing_to_read() {
        let dir = folder("save");
        let document = format!("{}\n", passed(1, "2026-12-18T03:08:57.2029752Z"));
        save(&dir, "2026-12-18T03:08:57.2029752Z", &run_id(1), &document).expect("saved");
        let name = "20261218T030857.202975200Z-00000000-0000-4000-8000-000000000001.json";
        assert_eq!(fs::read_to_string(dir.join(name)).expect("file"), document);

        // While a result is being written, no file has its final name and a
        // report reads nothing of it.
        let second = format!("{}\n", failed(2, "2026-12-18T03:08:58Z"));
        let second_name = entry_name("2026-12-18T03:08:58Z", &run_id(2)).expect("a name");
        let watched = |file: &mut File| {
            let (start, end) = second.as_bytes().split_at(second.len() / 2);
            file.write_all(start)?;
            file.sync_all()?;
            assert_eq!(
                names_in(&dir),
                [format!(".{second_name}.tmp"), name.to_owned()],
                "only the temporary file exists while the result is being written"
            );
            let stored = read(&dir).expect("readable");
            assert_eq!(
                (stored.entries.len(), stored.skipped, stored.unread),
                (1, 0, 0)
            );
            file.write_all(end)
        };
        assert_eq!(save_with(&dir, &second_name, watched), Ok(()));
        assert_eq!(names_in(&dir), [name.to_owned(), second_name.clone()]);
        assert_eq!(
            fs::read_to_string(dir.join(&second_name)).expect("file"),
            second
        );
        fs::remove_file(dir.join(&second_name)).expect("second result removed");

        // A write that stops half way: part of a result was written, and no
        // file that a report would read exists afterwards.
        let half = |file: &mut File| {
            file.write_all(&document.as_bytes()[..document.len() / 2])?;
            Err(io::Error::other("the disk is full"))
        };
        assert_eq!(save_with(&dir, "half.json", half), Err(Unusable));
        assert_eq!(
            names_in(&dir),
            [name],
            "no partial file and no temporary file is left"
        );

        // A temporary file that is already there is not written through, and
        // is not removed when the save fails.
        fs::write(dir.join(".taken.json.tmp"), b"someone else's").expect("foreign file");
        let never = |_: &mut File| -> io::Result<()> { panic!("an existing file is not opened") };
        assert_eq!(save_with(&dir, "taken.json", never), Err(Unusable));
        let kept = fs::read(dir.join(".taken.json.tmp")).expect("foreign file survives");
        assert_eq!(kept, b"someone else's");
        assert!(!dir.join("taken.json").exists());

        let stored = read(&dir).expect("readable");
        assert_eq!(
            (stored.entries.len(), stored.skipped, stored.unread),
            (1, 0, 0)
        );
        assert_eq!(stored.entries[0].run_id, run_id(1));
        // Saving needs a start time and a run id of the result format.
        assert_eq!(
            save(&dir, "yesterday", &run_id(2), &document),
            Err(Unusable)
        );
        assert_eq!(
            save(&dir, "2026-12-18T03:08:57Z", "run-2", &document),
            Err(Unusable)
        );
    }

    #[test]
    fn prepare_creates_a_missing_folder_and_refuses_what_cannot_take_a_file() {
        let dir = folder("prepare");
        let nested = dir.join("a").join("b");
        assert_eq!(prepare(&nested), Ok(()));
        assert!(nested.is_dir());
        assert_eq!(prepare(&nested), Ok(()), "an existing folder is accepted");
        assert!(
            names_in(&nested).is_empty(),
            "the file that checks the folder is removed again"
        );
        // A folder that exists and takes no file. Windows drops a space at
        // the end of a folder's name when it creates the folder and keeps it
        // in the path of a file inside, so no file can be created there.
        if cfg!(windows) {
            let spaced = dir.join("ends in a space ");
            assert_eq!(prepare(&spaced), Err(Unusable));
            assert!(dir.join("ends in a space").is_dir());
        }
        let file = dir.join("file");
        fs::write(&file, b"x").expect("file");
        assert_eq!(prepare(&file), Err(Unusable));
        assert_eq!(prepare(&file.join("below")), Err(Unusable));
        assert_eq!(prepare(Path::new("")), Err(Unusable));
        // Refused before the file system is asked: no share is contacted.
        for network in [
            r"\\server\share\history",
            "//server/share/history",
            r"\\?\C:\history",
        ] {
            assert_eq!(prepare(Path::new(network)), Err(Unusable), "{network}");
            assert!(read(Path::new(network)).is_err(), "{network}");
        }
        assert!(read(&dir.join("missing")).is_err());
        assert!(read(&file).is_err());
    }

    #[test]
    fn a_file_that_is_not_a_complete_result_is_never_an_entry() {
        let good = passed(1, "2026-12-18T03:08:57Z");
        assert!(parse_entry(good.to_string().as_bytes()).is_some());
        // A consumer ignores fields it does not know.
        let mut extended = good.clone();
        extended["added_later"] = json!({"any": ["thing"]});
        extended["steps"][0]["added_later"] = json!(1);
        extended["steps"][0]["assertions"][0]["added_later"] = json!(1);
        assert_eq!(entry(&extended), entry(&good));

        let text = good.to_string();
        for cut in [0, 1, text.len() / 2, text.len() - 1] {
            assert_eq!(parse_entry(&text.as_bytes()[..cut]), None, "cut at {cut}");
        }
        assert_eq!(parse_entry(b"\xff\xfe not text"), None);
        assert_eq!(parse_entry(b"[]"), None);
        assert_eq!(parse_entry(b"null"), None);
        assert_eq!(parse_entry(format!("{text}{text}").as_bytes()), None);

        let changed = |change: Edit<'_>| {
            let mut value = good.clone();
            change(&mut value);
            parse_entry(value.to_string().as_bytes())
        };
        let remove = |field: &'static str| {
            move |value: &mut Value| {
                value.as_object_mut().expect("object").remove(field);
            }
        };
        for field in [
            "schema_version",
            "run_id",
            "contract_id",
            "contract_sha256",
            "started_at",
            "environment",
            "status",
            "reason",
            "steps",
        ] {
            assert_eq!(changed(&remove(field)), None, "without {field}");
        }
        let bad: [(&str, Edit<'_>); 39] = [
            ("another schema", &|v| v["schema_version"] = json!(2)),
            ("schema as text", &|v| v["schema_version"] = json!("1")),
            ("run id", &|v| v["run_id"] = json!("../../outside")),
            ("run id case", &|v| {
                v["run_id"] = json!("00000000-0000-4000-8000-00000000000A")
            }),
            ("run id type", &|v| v["run_id"] = json!(7)),
            ("time", &|v| v["started_at"] = json!("yesterday")),
            ("time type", &|v| v["started_at"] = json!(1_797_000_000)),
            ("status", &|v| v["status"] = json!("PASSED")),
            ("status skipped", &|v| v["status"] = json!("skipped")),
            ("status type", &|v| v["status"] = json!(true)),
            ("contract id", &|v| v["contract_id"] = json!("Not A Slug")),
            ("contract id escape", &|v| {
                v["contract_id"] = json!("a\u{1b}[31m")
            }),
            ("contract id path", &|v| v["contract_id"] = json!("../x")),
            ("contract id type", &|v| v["contract_id"] = json!(["a"])),
            // Slugs, each with a key marker that format v2 refuses in an id.
            ("contract id key marker", &|v| {
                v["contract_id"] = json!(concat!("sk_", "test_abc"))
            }),
            ("contract id key marker inside", &|v| {
                v["contract_id"] = json!(concat!("my-rk_", "live_key"))
            }),
            ("contract id long token prefix", &|v| {
                v["contract_id"] = json!(concat!("github", "_pat_x"))
            }),
            ("contract id token", &|v| {
                v["contract_id"] = json!(concat!("gh", "p_", "0123456789abcdefghij"))
            }),
            ("step id key marker", &|v| {
                v["steps"][0]["id"] = json!(concat!("wh", "sec_abc"))
            }),
            ("step id token", &|v| {
                v["steps"][1]["id"] = json!(concat!("a-gh", "s_", "0123456789abcdefghij"))
            }),
            ("digest", &|v| v["contract_sha256"] = json!("abc")),
            ("digest case", &|v| {
                v["contract_sha256"] = json!(SHA_A.to_uppercase())
            }),
            ("environment", &|v| v["environment"] = json!("production")),
            ("remote without host", &|v| {
                v["environment"] = json!("remote")
            }),
            ("host without remote", &|v| {
                v["host"] = json!("api.example.com")
            }),
            ("reason type", &|v| v["reason"] = json!(5)),
            ("steps type", &|v| v["steps"] = json!({})),
            ("step id", &|v| v["steps"][0]["id"] = json!("Create Step")),
            ("step id repeats", &|v| {
                v["steps"][1]["id"] = json!("create")
            }),
            ("step status", &|v| {
                v["steps"][0]["status"] = json!("invalid")
            }),
            ("step status word", &|v| {
                v["steps"][0]["status"] = json!("ok")
            }),
            ("step reason type", &|v| v["steps"][0]["reason"] = json!(1)),
            ("checks type", &|v| {
                v["steps"][0]["assertions"] = json!("none")
            }),
            ("outcome", &|v| {
                v["steps"][0]["assertions"][0]["outcome"] = json!("maybe")
            }),
            ("operator type", &|v| {
                v["steps"][0]["assertions"][0]["operator"] = json!(1)
            }),
            ("check reason type", &|v| {
                v["steps"][0]["assertions"][0]["reason"] = json!([])
            }),
            ("pointer type", &|v| {
                v["steps"][0]["assertions"][0]["pointer"] = json!(7)
            }),
            ("pointer null", &|v| {
                v["steps"][0]["assertions"][0]["pointer"] = Value::Null
            }),
            ("pointer list", &|v| {
                v["steps"][0]["assertions"][0]["pointer"] = json!(["/a"])
            }),
        ];
        for (what, change) in bad {
            assert_eq!(changed(change), None, "{what}");
        }
        // A slug that only resembles a marker is an id like any other: a
        // short token prefix needs 20 letters or digits behind it.
        for near in [
            concat!("gh", "p_", "0123456789abcdefghi"),
            "ghs_short",
            "sk-test-abc",
            "github-pat-x",
            "highs_and_lows",
        ] {
            assert!(
                changed(&|v| v["contract_id"] = json!(near)).is_some(),
                "{near}"
            );
            assert!(
                changed(&|v| v["steps"][0]["id"] = json!(near)).is_some(),
                "{near}"
            );
        }
        // The limits of the contract format bound what a result can hold.
        let many_steps: Vec<Value> = (0..=MAX_STEPS)
            .map(|index| step(&format!("s{index}"), "passed", vec![]))
            .collect();
        assert_eq!(changed(&|v| v["steps"] = json!(many_steps)), None);
        let at_limit = many_steps[1..].to_vec();
        assert!(changed(&|v| v["steps"] = json!(at_limit)).is_some());
        let many_checks: Vec<Value> = (0..=MAX_ASSERTIONS)
            .map(|_| check("status_is", None))
            .collect();
        assert_eq!(
            changed(&|v| v["steps"][0]["assertions"] = json!(many_checks)),
            None
        );
        let at_limit = many_checks[1..].to_vec();
        assert!(changed(&|v| v["steps"][0]["assertions"] = json!(at_limit)).is_some());
        // A check may have no pointer, as `status_is` has none. Checks are
        // told apart by their pointers, and no pointer is kept as text.
        let pointers = |first: Value, second: Value| {
            let read = changed(&|v| v["steps"][0]["assertions"] = json!([first, second]));
            let checks = read.expect("a result").steps.remove(0).checks;
            (checks[0].pointer, checks[1].pointer)
        };
        let (none, some) = pointers(bare("status_is", None), check_at("json_equals", "/a", None));
        assert!(none.is_none() && some.is_some());
        let (a, b) = pointers(
            check_at("json_equals", "/a", None),
            check_at("json_equals", "/b", None),
        );
        assert_ne!(a, b);
        let (a, again) = pointers(
            check_at("json_equals", "/a", None),
            check_at("json_exists", "/a", None),
        );
        assert_eq!(a, again);
        // A remote result names its host.
        let remote = |host: Value| {
            changed(&|v| {
                v["environment"] = json!("remote");
                v["host"] = host.clone();
            })
        };
        let entry = remote(json!("api.stripe.com")).expect("remote result");
        assert_eq!(
            (entry.environment, entry.host.as_deref()),
            ("remote", Some("api.stripe.com"))
        );
        for host in [
            json!("API.STRIPE.COM"),
            json!("127.0.0.1"),
            json!("a b"),
            json!(null),
        ] {
            assert_eq!(remote(host.clone()), None, "{host}");
        }
    }

    #[test]
    fn text_from_a_file_is_replaced_by_the_fixed_words_of_the_result_format() {
        let mut value = failed(1, "2026-12-18T03:08:57Z");
        value["reason"] = json!("PLANTED run reason");
        value["steps"][1]["reason"] = json!("PLANTED step reason");
        value["steps"][1]["assertions"][0]["operator"] = json!("PLANTED operator");
        value["steps"][1]["assertions"][1]["reason"] = json!("PLANTED check reason");
        let read = entry(&value);
        assert_eq!(read.reason, Some("unrecognized reason"));
        assert_eq!(read.steps[1].checks[0].operator, "unrecognized");
        assert_eq!(read.steps[1].checks[1].reason, Some("unrecognized reason"));
        assert_eq!(read.steps[1].checks[1].operator, "json_equals_capture");
        assert!(!format!("{read:?}").contains("PLANTED"));

        // Every fixed reason and operator is kept as it is.
        let reasons = [
            "invalid contract",
            "remote host not confirmed",
            "connection failed",
            "run cancelled",
            "runtime unavailable",
        ];
        for reason in reasons {
            let mut value = passed(1, "2026-12-18T03:08:57Z");
            value["reason"] = json!(reason);
            assert_eq!(entry_reason(&value), Some(reason));
        }
        // A reason of an assertion is not a reason of a run, and the reverse.
        let mut value = passed(1, "2026-12-18T03:08:57Z");
        value["reason"] = json!(VALUE_DIFFERS);
        assert_eq!(entry_reason(&value), Some("unrecognized reason"));
        value["reason"] = Value::Null;
        value["steps"][0]["assertions"][0]["outcome"] = json!("failed");
        value["steps"][0]["assertions"][0]["reason"] = json!("connection failed");
        assert_eq!(
            entry(&value).steps[0].checks[0].reason,
            Some("unrecognized reason")
        );
    }

    fn entry_reason(value: &Value) -> Option<&'static str> {
        entry(value).reason
    }

    #[test]
    fn a_contract_that_passed_and_now_fails_is_flagged_with_both_times() {
        let report = report_of(&[
            // Given out of order: a report orders by start time.
            failed(2, "2026-12-18T04:00:00.25Z"),
            passed(1, "2026-12-17T04:00:01Z"),
        ]);
        let json = parsed(&report);
        assert_eq!(json["history_version"], 1);
        assert_eq!(json["results_read"], 2);
        assert_eq!(json["files_skipped"], 0);
        assert_eq!(json["files_not_read"], 0);
        assert_eq!(json["not_run"], json!([]));
        let contract = &json["contracts"][0];
        assert_eq!(json["contracts"].as_array().expect("contracts").len(), 1);
        assert_eq!(contract["contract_id"], "invoice-roundtrip");
        assert_eq!(contract["environment"], "local-demo");
        assert!(contract.get("host").is_none());
        let current = json!({"status": "assertion_failed", "since": "2026-12-18T04:00:00.25Z",
                             "runs": 1, "failing": failing_retrieve()});
        assert_eq!(contract["current"], current);
        let runs = json!([
            {"run_id": run_id(1), "started_at": "2026-12-17T04:00:01Z", "status": "passed",
             "reason": null, "contract_sha256": SHA_A},
            {"run_id": run_id(2), "started_at": "2026-12-18T04:00:00.25Z",
             "status": "assertion_failed", "reason": null, "contract_sha256": SHA_A},
        ]);
        assert_eq!(contract["runs"], runs);
        let changes = json!([{
            "at": "2026-12-18T04:00:00.25Z",
            "run_id": run_id(2),
            "previous_at": "2026-12-17T04:00:01Z",
            "previous_run_id": run_id(1),
            "from": "passed",
            "to": "assertion_failed",
            "contract_changed": false,
            "steps": [{
                "id": "retrieve",
                "from": "passed",
                "to": "assertion_failed",
                "assertions_compared": true,
                "assertions": [{
                    "index": 2,
                    "operator": "json_equals_capture",
                    "from": "passed",
                    "to": "failed",
                    "reason": VALUE_DIFFERS,
                    "previous_reason": null,
                }],
            }],
        }]);
        assert_eq!(contract["changes"], changes);

        let expected = "history: 2 result(s) read\n\
            \n\
            invoice-roundtrip (local-demo): 2 run(s)\n\
            \x20 now: assertion_failed since 2026-12-18T04:00:00.25Z (1 judged run(s))\n\
            \x20   failing step retrieve:\n\
            \x20     assertion 2 (json_equals_capture): value differs from the expected value\n\
            \x20 changed at 2026-12-18T04:00:00.25Z: passed -> assertion_failed \
            (previous judged run 2026-12-17T04:00:01Z)\n\
            \x20   step retrieve: passed -> assertion_failed\n\
            \x20     assertion 2 (json_equals_capture): passed -> failed \
            (value differs from the expected value)\n\
            \x20 runs, newest first:\n\
            \x20   2026-12-18T04:00:00.25Z  assertion_failed\n\
            \x20   2026-12-17T04:00:01Z  passed\n";
        assert_eq!(report.text(), expected);
        let expected = "#### Run history\n\
            \n\
            2 result(s) read.\n\
            \n\
            | Contract | Environment | Runs | Latest run | Behavior now | Since |\n\
            | --- | --- | --- | --- | --- | --- |\n\
            | `invoice-roundtrip` | `local-demo` | 2 | `assertion_failed` | `assertion_failed` \
            | `2026-12-18T04:00:00.25Z` |\n\
            \n\
            Failing now:\n\
            \n\
            - `invoice-roundtrip` (`local-demo`), step `retrieve`, assertion 2 \
            (`json_equals_capture`): value differs from the expected value\n\
            \n\
            Behavior changes between judged runs, newest first:\n\
            \n\
            - `invoice-roundtrip` (`local-demo`) at `2026-12-18T04:00:00.25Z`: `passed` -> \
            `assertion_failed` (previous judged run `2026-12-17T04:00:01Z`)\n\
            \x20 - step `retrieve`: `passed` -> `assertion_failed`\n\
            \x20   - assertion 2 (`json_equals_capture`): passed -> failed \
            (value differs from the expected value)\n";
        assert_eq!(report.markdown(), expected);
        // A pointer is copied from a contract and is never shown.
        for shown in [report.text(), report.json(), report.markdown()] {
            assert!(!shown.contains("planted"), "{shown}");
        }
    }

    #[test]
    fn a_contract_that_failed_and_now_passes_is_flagged_the_same_way() {
        let report = report_of(&[
            passed(1, "2026-12-16T04:00:00Z"),
            failed(2, "2026-12-17T04:00:00Z"),
            failed(3, "2026-12-18T04:00:00Z"),
            passed(4, "2026-12-19T04:00:00Z"),
            passed(5, "2026-12-20T04:00:00Z"),
        ]);
        let json = parsed(&report);
        let contract = &json["contracts"][0];
        let current = json!({"status": "passed", "since": "2026-12-19T04:00:00Z", "runs": 2,
                             "failing": []});
        assert_eq!(contract["current"], current);
        let changes = contract["changes"].as_array().expect("changes");
        assert_eq!(
            changes.len(),
            2,
            "two runs that fail alike are not a change"
        );
        assert_eq!(changes[0]["from"], "passed");
        assert_eq!(changes[0]["to"], "assertion_failed");
        assert_eq!(changes[0]["at"], "2026-12-17T04:00:00Z");
        let recovered = &changes[1];
        assert_eq!(recovered["from"], "assertion_failed");
        assert_eq!(recovered["to"], "passed");
        assert_eq!(recovered["at"], "2026-12-19T04:00:00Z");
        assert_eq!(recovered["previous_at"], "2026-12-18T04:00:00Z");
        let assertion = json!({"index": 2, "operator": "json_equals_capture", "from": "failed",
            "to": "passed", "reason": null, "previous_reason": VALUE_DIFFERS});
        assert_eq!(recovered["steps"][0]["assertions"], json!([assertion]));
        let text = report.text();
        let newest = "  changed at 2026-12-19T04:00:00Z: assertion_failed -> passed \
            (previous judged run 2026-12-18T04:00:00Z)\n\
            \x20   step retrieve: assertion_failed -> passed\n\
            \x20     assertion 2 (json_equals_capture): failed -> passed \
            (was: value differs from the expected value)\n\
            \x20 changed at 2026-12-17T04:00:00Z: passed -> assertion_failed";
        assert!(text.contains(newest), "{text}");
        assert!(text.contains("  now: passed since 2026-12-19T04:00:00Z (2 judged run(s))\n"));
        // Nothing fails now, so no report names a failing step.
        assert!(!text.contains("failing step"), "{text}");
        assert!(!report.markdown().contains("Failing now:"));
    }

    #[test]
    fn runs_that_behave_alike_are_not_a_change() {
        let report = report_of(&[
            passed(1, "2026-12-16T04:00:00Z"),
            passed(2, "2026-12-17T04:00:00Z"),
            passed(3, "2026-12-18T04:00:00Z"),
        ]);
        assert_eq!(parsed(&report)["contracts"][0]["changes"], json!([]));
        let text = report.text();
        assert!(
            text.contains("  no behavior change between judged runs\n"),
            "{text}"
        );
        assert!(text.contains("  now: passed since 2026-12-16T04:00:00Z (3 judged run(s))\n"));
        assert!(!text.contains("changed at"));
        // Nothing saved yet is a report too.
        let empty = report_of(&[]);
        assert_eq!(empty.text(), "history: 0 result(s) read\n");
        let json = parsed(&empty);
        assert_eq!(json["contracts"], json!([]));
        assert_eq!(json["results_read"], 0);
    }

    #[test]
    fn a_run_that_could_not_be_completed_is_listed_and_never_compared() {
        // Passed, then no answer, then failed: the change is between the two
        // runs that were judged, and the run in between is not a behavior.
        let report = report_of(&[
            passed(1, "2026-12-16T04:00:00Z"),
            errored(2, "2026-12-17T04:00:00Z"),
            failed(3, "2026-12-18T04:00:00Z"),
            errored(4, "2026-12-19T04:00:00Z"),
        ]);
        let json = parsed(&report);
        let contract = &json["contracts"][0];
        let changes = contract["changes"].as_array().expect("changes");
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0]["previous_at"], "2026-12-16T04:00:00Z");
        assert_eq!(changes[0]["at"], "2026-12-18T04:00:00Z");
        let current = json!({"status": "assertion_failed", "since": "2026-12-18T04:00:00Z",
                             "runs": 1, "failing": failing_retrieve()});
        assert_eq!(contract["current"], current);
        assert_eq!(contract["runs"][1]["status"], "execution_error");
        assert_eq!(contract["runs"][1]["reason"], "connection failed");
        let text = report.text();
        let latest = "  latest run was not judged: execution_error (connection failed) at \
                      2026-12-19T04:00:00Z\n";
        assert!(text.contains(latest), "{text}");
        assert!(text.contains("    2026-12-17T04:00:00Z  execution_error (connection failed)\n"));

        // Only runs that could not be completed: there is no behavior to report.
        let report = report_of(&[errored(1, "2026-12-16T04:00:00Z")]);
        assert_eq!(parsed(&report)["contracts"][0]["current"], Value::Null);
        assert!(report.text().contains("  now: no judged run\n"));
        // An error between two passes does not break the series or flag a change.
        let report = report_of(&[
            passed(1, "2026-12-16T04:00:00Z"),
            errored(2, "2026-12-17T04:00:00Z"),
            passed(3, "2026-12-18T04:00:00Z"),
        ]);
        let json = parsed(&report);
        assert_eq!(json["contracts"][0]["changes"], json!([]));
        let current = json!({"status": "passed", "since": "2026-12-16T04:00:00Z", "runs": 2,
                             "failing": []});
        assert_eq!(json["contracts"][0]["current"], current);
    }

    #[test]
    fn a_failure_that_moves_to_another_step_or_assertion_is_a_change() {
        // Both runs fail. First `create` fails; then `create` passes and
        // `retrieve`, which was skipped before, fails.
        let first = result(
            1,
            "2026-12-17T04:00:00Z",
            "assertion_failed",
            vec![
                step(
                    "create",
                    "assertion_failed",
                    vec![
                        check(
                            "status_is",
                            Some("response status differs from the expected status"),
                        ),
                        check("json_equals", None),
                    ],
                ),
                step("retrieve", "skipped", vec![]),
            ],
        );
        let report = report_of(&[first.clone(), failed(2, "2026-12-18T04:00:00Z")]);
        let json = parsed(&report);
        let change = &json["contracts"][0]["changes"][0];
        assert_eq!(change["from"], "assertion_failed");
        assert_eq!(change["to"], "assertion_failed");
        let steps = json!([
            {"id": "create", "from": "assertion_failed", "to": "passed",
             "assertions_compared": true,
             "assertions": [{"index": 1, "operator": "status_is", "from": "failed", "to": "passed",
                             "reason": null,
                             "previous_reason": "response status differs from the expected status"}]},
            {"id": "retrieve", "from": "not evaluated", "to": "assertion_failed",
             "assertions_compared": false,
             "assertions": [{"index": 2, "operator": "json_equals_capture",
                             "from": "not evaluated", "to": "failed", "reason": VALUE_DIFFERS,
                             "previous_reason": null}]},
        ]);
        assert_eq!(change["steps"], steps);
        let text = report.text();
        let lines = "    step create: assertion_failed -> passed\n\
            \x20     assertion 1 (status_is): failed -> passed \
            (was: response status differs from the expected status)\n\
            \x20   step retrieve: not evaluated -> assertion_failed\n\
            \x20     assertion 2 (json_equals_capture): not evaluated -> failed \
            (value differs from the expected value)\n\
            \x20 runs, newest first:\n";
        assert!(text.contains(lines), "{text}");
        let markdown = report.markdown();
        let lines = "  - step `create`: `assertion_failed` -> `passed`\n\
            \x20   - assertion 1 (`status_is`): failed -> passed \
            (was: response status differs from the expected status)\n\
            \x20 - step `retrieve`: not evaluated -> `assertion_failed`\n\
            \x20   - assertion 2 (`json_equals_capture`): not evaluated -> failed \
            (value differs from the expected value)\n";
        assert!(markdown.contains(lines), "{markdown}");

        // The same step fails in both runs, for another reason.
        let mut other = failed(3, "2026-12-19T04:00:00Z");
        other["steps"][1]["assertions"][1]["reason"] = json!("no value exists at the pointer");
        let report = report_of(&[failed(2, "2026-12-18T04:00:00Z"), other]);
        let json = parsed(&report);
        let assertion = json!({"index": 2, "operator": "json_equals_capture", "from": "failed",
            "to": "failed", "reason": "no value exists at the pointer",
            "previous_reason": VALUE_DIFFERS});
        assert_eq!(
            json["contracts"][0]["changes"][0]["steps"][0]["assertions"],
            json!([assertion])
        );
        let line = "      assertion 2 (json_equals_capture): failed -> failed \
                    (no value exists at the pointer; was: value differs from the expected value)\n";
        assert!(report.text().contains(line), "{}", report.text());
        let line = "    - assertion 2 (`json_equals_capture`): failed -> failed \
                    (no value exists at the pointer; was: value differs from the expected value)\n";
        assert!(report.markdown().contains(line), "{}", report.markdown());

        // A step that became skipped is not reported as a step that changed.
        let report = report_of(&[failed(2, "2026-12-18T04:00:00Z"), {
            let mut later = first;
            later["run_id"] = json!(run_id(9));
            later["started_at"] = json!("2026-12-20T04:00:00Z");
            later
        }]);
        let json = parsed(&report);
        let steps = json["contracts"][0]["changes"][0]["steps"]
            .as_array()
            .expect("steps");
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0]["id"], "create");
        assert_eq!(steps[0]["from"], "passed");
    }

    #[test]
    fn runs_with_different_checks_are_compared_by_step_only() {
        // The contract was edited between the runs: the second run lists one
        // check more, so its assertions cannot be matched one by one.
        let mut edited = failed(2, "2026-12-18T04:00:00Z");
        edited["contract_sha256"] = json!(SHA_B);
        let checks = edited["steps"][1]["assertions"]
            .as_array_mut()
            .expect("checks");
        checks.insert(0, check("json_exists", None));
        let report = report_of(&[passed(1, "2026-12-17T04:00:00Z"), edited]);
        let json = parsed(&report);
        let change = &json["contracts"][0]["changes"][0];
        assert_eq!(change["contract_changed"], true);
        let step = json!({"id": "retrieve", "from": "passed", "to": "assertion_failed",
                          "assertions_compared": false, "assertions": []});
        assert_eq!(change["steps"], json!([step]));
        let text = report.text();
        let lines =
            "(previous judged run 2026-12-17T04:00:00Z); the contract file differs between \
            these runs\n\
            \x20   step retrieve: passed -> assertion_failed\n\
            \x20     assertions not compared: the two runs list different checks for this step\n";
        assert!(text.contains(lines), "{text}");
        let markdown = report.markdown();
        let lines =
            "(previous judged run `2026-12-17T04:00:00Z`); the contract file differs between \
            these runs\n\
            \x20 - step `retrieve`: `passed` -> `assertion_failed`\n\
            \x20   - assertions not compared: the two runs list different checks for this step\n";
        assert!(markdown.contains(lines), "{markdown}");
        // Same number of checks with another operator is not comparable either.
        let mut swapped = failed(3, "2026-12-19T04:00:00Z");
        swapped["steps"][1]["assertions"][0]["operator"] = json!("json_exists");
        let report = report_of(&[passed(1, "2026-12-17T04:00:00Z"), swapped]);
        let json = parsed(&report);
        let step = &json["contracts"][0]["changes"][0]["steps"][0];
        assert_eq!(step["assertions_compared"], false);
        assert_eq!(
            json["contracts"][0]["changes"][0]["contract_changed"],
            false
        );
        // Neither is the same operator at another pointer.
        let mut moved = failed(4, "2026-12-19T04:00:00Z");
        moved["steps"][1]["assertions"][1]["pointer"] = json!("/another-pointer");
        let report = report_of(&[passed(1, "2026-12-17T04:00:00Z"), moved]);
        let step = &parsed(&report)["contracts"][0]["changes"][0]["steps"][0];
        assert_eq!(step["assertions_compared"], false);
        assert_eq!(step["assertions"], json!([]));
        // Neither is a list that holds only the start of the other one: a
        // list that was not read to its end lists only its failed checks.
        let mut shorter = failed(5, "2026-12-19T04:00:00Z");
        shorter["steps"][1]["assertions"] = json!([check(
            "status_is",
            Some("response status differs from the expected status"),
        )]);
        let report = report_of(&[passed(1, "2026-12-17T04:00:00Z"), shorter]);
        let step = &parsed(&report)["contracts"][0]["changes"][0]["steps"][0];
        assert_eq!(step["assertions_compared"], false);
        assert_eq!(step["assertions"], json!([]));
    }

    #[test]
    fn a_step_that_keeps_failing_with_other_checks_is_a_change_that_is_not_compared() {
        const COUNT: &str = "item count differs from the expected count";
        const TWICE: &str = "an item appears more than once";
        let paged = |number: u32, started_at: &str, checks: Vec<Value>| {
            let steps = vec![step("paged", "assertion_failed", checks)];
            result(number, started_at, "assertion_failed", steps)
        };
        // The list was read to its end: every check is listed.
        let whole = |number, started_at| {
            let checks = vec![
                bare("status_is", None),
                check_at("json_equals", "/object", None),
                check_at("json_items_unique", "/data", Some(COUNT)),
            ];
            paged(number, started_at, checks)
        };
        // The list was not read to its end: only the failed check is listed.
        let cut = |number, started_at, pointer: &str, reason| {
            let checks = vec![check_at("json_items_unique", pointer, Some(reason))];
            paged(number, started_at, checks)
        };
        let expected = json!([{"id": "paged", "from": "assertion_failed",
            "to": "assertion_failed", "assertions_compared": false, "assertions": []}]);
        let lines = "  changed at 2026-12-18T04:00:00Z: assertion_failed -> assertion_failed \
            (previous judged run 2026-12-17T04:00:00Z)\n\
            \x20   step paged: assertion_failed -> assertion_failed\n\
            \x20     assertions not compared: the two runs list different checks for this step\n\
            \x20 runs, newest first:\n";
        let first = "2026-12-17T04:00:00Z";
        let second = "2026-12-18T04:00:00Z";
        for (earlier, later) in [
            (whole(1, first), cut(2, second, "/data", TWICE)),
            (cut(1, first, "/data", TWICE), whole(2, second)),
            // Two lists that were cut short, with another check failing.
            (
                cut(1, first, "/data", TWICE),
                cut(2, second, "/items", TWICE),
            ),
        ] {
            let report = report_of(&[earlier, later]);
            let json = parsed(&report);
            let changes = json["contracts"][0]["changes"].as_array().expect("changes");
            assert_eq!(changes.len(), 1, "{json}");
            assert_eq!(changes[0]["steps"], expected);
            assert!(report.text().contains(lines), "{}", report.text());
        }
        // The same check failing for another reason is compared as usual.
        let report = report_of(&[
            cut(1, first, "/data", TWICE),
            cut(2, second, "/data", COUNT),
        ]);
        let step = &parsed(&report)["contracts"][0]["changes"][0]["steps"][0];
        assert_eq!(step["assertions_compared"], true);
        assert_eq!(step["assertions"][0]["previous_reason"], TWICE);
        assert_eq!(step["assertions"][0]["reason"], COUNT);
        // The same checks with the same outcomes are no change, and neither
        // are other checks that all pass: the API behaves as it did.
        for (earlier, later) in [
            (
                cut(1, first, "/data", TWICE),
                cut(2, second, "/data", TWICE),
            ),
            (whole(1, first), whole(2, second)),
            (passed(1, first), {
                let mut edited = passed(2, second);
                edited["steps"][1]["assertions"] = json!([bare("status_is", None)]);
                edited
            }),
        ] {
            let report = report_of(&[earlier, later]);
            assert_eq!(parsed(&report)["contracts"][0]["changes"], json!([]));
        }
    }

    #[test]
    fn what_fails_now_is_the_failed_step_of_a_run_that_failed() {
        const STATUS: &str = "response status differs from the expected status";
        // `create` fails at its first check, and `retrieve` is skipped.
        let first_step = |number: u32, started_at: &str| {
            let steps = vec![
                step(
                    "create",
                    "assertion_failed",
                    vec![check("status_is", Some(STATUS)), check("json_equals", None)],
                ),
                step("retrieve", "skipped", vec![]),
            ];
            result(number, started_at, "assertion_failed", steps)
        };
        let report = report_of(&[first_step(1, "2026-12-17T04:00:00Z")]);
        let failing = json!([{"id": "create", "assertions": [
            {"index": 1, "operator": "status_is", "reason": STATUS},
        ]}]);
        assert_eq!(
            parsed(&report)["contracts"][0]["current"]["failing"],
            failing
        );
        let text = report.text();
        let lines = "  now: assertion_failed since 2026-12-17T04:00:00Z (1 judged run(s))\n\
            \x20   failing step create:\n\
            \x20     assertion 1 (status_is): response status differs from the expected status\n\
            \x20 no behavior change between judged runs\n";
        assert!(text.contains(lines), "{text}");
        let markdown = report.markdown();
        let lines = "\nFailing now:\n\n\
            - `invoice-roundtrip` (`local-demo`), step `create`, assertion 1 (`status_is`): \
            response status differs from the expected status\n\
            \nNo behavior change between judged runs.\n";
        assert!(markdown.contains(lines), "{markdown}");

        // A failed step that lists no check has a line of its own.
        let mut without_checks = first_step(2, "2026-12-18T04:00:00Z");
        without_checks["steps"][0]["assertions"] = json!([]);
        let report = report_of(&[without_checks]);
        assert_eq!(
            parsed(&report)["contracts"][0]["current"]["failing"],
            json!([{"id": "create", "assertions": []}])
        );
        let text = report.text();
        let lines = "    failing step create:\n  no behavior change between judged runs\n";
        assert!(text.contains(lines), "{text}");
        let markdown = report.markdown();
        let lines = "\nFailing now:\n\n\
            - `invoice-roundtrip` (`local-demo`), step `create`\n\
            \nNo behavior change between judged runs.\n";
        assert!(markdown.contains(lines), "{markdown}");

        // A file that says its run passed is taken at its word. `briven run`
        // writes no such file, and nothing of it is listed as failing,
        // whatever its steps say.
        let mut contradicts_itself = failed(3, "2026-12-19T04:00:00Z");
        contradicts_itself["status"] = json!("passed");
        let report = report_of(&[contradicts_itself]);
        let current = &parsed(&report)["contracts"][0]["current"];
        assert_eq!(current["status"], "passed");
        assert_eq!(current["failing"], json!([]));
        assert!(!report.text().contains("failing step"), "{}", report.text());
        let markdown = report.markdown();
        assert!(!markdown.contains("Failing now"), "{markdown}");
    }

    #[test]
    fn a_long_list_of_what_fails_now_is_cut_in_the_markdown_report() {
        const COUNT: &str = "item count differs from the expected count";
        // Three contracts that each fail seven checks of one step, and one
        // with a failed step that lists no check: 22 lines.
        let mut values = Vec::new();
        for (number, id) in [(1, "alpha"), (2, "beta"), (3, "gamma")] {
            let checks = (0..7)
                .map(|index| check_at("json_items_unique", &format!("/list/{index}"), Some(COUNT)));
            let steps = vec![step("paged", "assertion_failed", checks.collect())];
            let mut value = result(number, "2026-12-18T04:00:00Z", "assertion_failed", steps);
            value["contract_id"] = json!(id);
            values.push(value);
        }
        let steps = vec![step("paged", "assertion_failed", vec![])];
        let mut value = result(4, "2026-12-18T04:00:00Z", "assertion_failed", steps);
        value["contract_id"] = json!("delta");
        values.push(value);
        let report = report_of(&values);
        let markdown = report.markdown();
        assert_eq!(
            markdown.matches(", step `paged`").count(),
            SHOWN,
            "{markdown}"
        );
        let cut = "(`json_items_unique`): item count differs from the expected count\n\
            - ... and 2 more failing step(s) or assertion(s)\n\
            \nNo behavior change between judged runs.\n";
        assert!(markdown.contains(cut), "{markdown}");
        // The text report lists them under each contract, and the JSON
        // report holds all of them.
        assert_eq!(report.text().matches("      assertion ").count(), 21);
        let json = parsed(&report);
        let contracts = json["contracts"].as_array().expect("contracts");
        let listed = |contract: &Value| {
            let assertions = &contract["current"]["failing"][0]["assertions"];
            assertions.as_array().expect("assertions").len()
        };
        assert_eq!(contracts.iter().map(listed).sum::<usize>(), 21);
    }

    #[test]
    fn steps_are_matched_by_id_wherever_they_stand() {
        // The contract gained a first step, so `create` and `retrieve` moved
        // down. They behave as before.
        let mut steps = failing_steps();
        steps.insert(0, step("prepare", "passed", vec![check("status_is", None)]));
        let mut longer = result(2, "2026-12-18T04:00:00Z", "assertion_failed", steps);
        longer["contract_sha256"] = json!(SHA_B);
        let report = report_of(&[failed(1, "2026-12-17T04:00:00Z"), longer]);
        assert_eq!(parsed(&report)["contracts"][0]["changes"], json!([]));
        // The same two steps in the other order.
        let mut steps = failing_steps();
        steps.reverse();
        let swapped = result(3, "2026-12-18T04:00:00Z", "assertion_failed", steps);
        let report = report_of(&[failed(1, "2026-12-17T04:00:00Z"), swapped]);
        assert_eq!(parsed(&report)["contracts"][0]["changes"], json!([]));
    }

    #[test]
    fn a_run_status_that_changes_is_a_change_even_if_no_step_of_the_later_run_differs() {
        // The step that failed is no longer part of the contract.
        let steps = vec![passing_steps().remove(0)];
        let mut shorter = result(2, "2026-12-18T04:00:00Z", "passed", steps);
        shorter["contract_sha256"] = json!(SHA_B);
        let report = report_of(&[failed(1, "2026-12-17T04:00:00Z"), shorter]);
        let json = parsed(&report);
        let changes = json["contracts"][0]["changes"].as_array().expect("changes");
        assert_eq!(changes.len(), 1, "{json}");
        assert_eq!(changes[0]["from"], "assertion_failed");
        assert_eq!(changes[0]["to"], "passed");
        assert_eq!(changes[0]["contract_changed"], true);
        assert_eq!(changes[0]["steps"], json!([]));
        let lines = "  changed at 2026-12-18T04:00:00Z: assertion_failed -> passed \
            (previous judged run 2026-12-17T04:00:00Z); the contract file differs between \
            these runs\n\
            \x20 runs, newest first:\n";
        assert!(report.text().contains(lines), "{}", report.text());
    }

    #[test]
    fn runs_are_ordered_by_time_whatever_the_number_of_fraction_digits() {
        // As text, "04:00:00.5Z" sorts before "04:00:00Z"; in time it is later.
        let early = "2026-12-18T04:00:00Z";
        let late = "2026-12-18T04:00:00.5Z";
        assert!(late < early);
        for runs in [
            [passed(1, early), failed(2, late)],
            [failed(2, late), passed(1, early)],
        ] {
            let report = report_of(&runs);
            let json = parsed(&report);
            let contract = &json["contracts"][0];
            assert_eq!(contract["changes"].as_array().expect("changes").len(), 1);
            let change = &contract["changes"][0];
            assert_eq!(change["from"], "passed");
            assert_eq!(change["to"], "assertion_failed");
            assert_eq!(change["at"], late);
            assert_eq!(change["previous_at"], early);
            assert_eq!(contract["current"]["since"], late);
            assert_eq!(contract["runs"][0]["started_at"], early);
            assert_eq!(contract["runs"][1]["started_at"], late);
        }
    }

    #[test]
    fn each_contract_and_environment_has_its_own_series() {
        // The same contract against a mock and against its host: a pass at
        // one and a failure at the other is not a change of behavior.
        let mut remote = failed(2, "2026-12-18T04:00:00Z");
        remote["environment"] = json!("remote");
        remote["host"] = json!("api.stripe.com");
        let mut other = failed(3, "2026-12-18T05:00:00Z");
        other["contract_id"] = json!("another-contract");
        let report = report_of(&[passed(1, "2026-12-17T04:00:00Z"), remote, other]);
        let json = parsed(&report);
        let contracts = json["contracts"].as_array().expect("contracts");
        let keys: Vec<(&str, &str, Option<&str>)> = contracts
            .iter()
            .map(|c| {
                let id = c["contract_id"].as_str().expect("id");
                let environment = c["environment"].as_str().expect("environment");
                (id, environment, c.get("host").and_then(Value::as_str))
            })
            .collect();
        let expected = [
            ("another-contract", "local-demo", None),
            ("invoice-roundtrip", "local-demo", None),
            ("invoice-roundtrip", "remote", Some("api.stripe.com")),
        ];
        assert_eq!(keys, expected);
        for contract in contracts {
            assert_eq!(contract["changes"], json!([]), "{contract}");
        }
        let text = report.text();
        assert!(
            text.contains("\ninvoice-roundtrip (remote, api.stripe.com): 1 run(s)\n"),
            "{text}"
        );
        assert!(
            text.contains("\ninvoice-roundtrip (local-demo): 1 run(s)\n"),
            "{text}"
        );
    }

    #[test]
    fn a_refused_run_is_listed_apart_and_named_only_by_a_known_file_hash() {
        let report = report_of(&[
            passed(1, "2026-12-17T04:00:00Z"),
            refused(
                2,
                "2026-12-18T04:00:00Z",
                "remote host not confirmed",
                Some(SHA_A),
            ),
            refused(3, "2026-12-18T05:00:00Z", "invalid contract", Some(SHA_B)),
            refused(4, "2026-12-18T06:00:00Z", "contract file unreadable", None),
        ]);
        let json = parsed(&report);
        assert_eq!(json["results_read"], 4);
        // A refusal is not a run of the contract and changes nothing in its series.
        assert_eq!(
            json["contracts"][0]["runs"].as_array().expect("runs").len(),
            1
        );
        assert_eq!(json["contracts"][0]["changes"], json!([]));
        let not_run = json!([
            {"run_id": run_id(2), "started_at": "2026-12-18T04:00:00Z", "status": "invalid",
             "reason": "remote host not confirmed", "contract_sha256": SHA_A,
             "contract_id": "invoice-roundtrip"},
            {"run_id": run_id(3), "started_at": "2026-12-18T05:00:00Z", "status": "invalid",
             "reason": "invalid contract", "contract_sha256": SHA_B, "contract_id": null},
            {"run_id": run_id(4), "started_at": "2026-12-18T06:00:00Z", "status": "invalid",
             "reason": "contract file unreadable", "contract_sha256": null, "contract_id": null},
        ]);
        assert_eq!(json["not_run"], not_run);
        let section = "\nnot run: 3 result(s) without a contract id, newest first\n\
            \x20 2026-12-18T06:00:00Z  invalid (contract file unreadable)\n\
            \x20 2026-12-18T05:00:00Z  invalid (invalid contract)\n\
            \x20 2026-12-18T04:00:00Z  invalid (remote host not confirmed)  \
            same file as contract invoice-roundtrip\n";
        assert!(report.text().ends_with(section), "{}", report.text());

        // One file hash seen under two contract ids names neither.
        let mut renamed = passed(5, "2026-12-17T05:00:00Z");
        renamed["contract_id"] = json!("renamed-contract");
        let report = report_of(&[
            passed(1, "2026-12-17T04:00:00Z"),
            renamed,
            refused(
                2,
                "2026-12-18T04:00:00Z",
                "remote host not confirmed",
                Some(SHA_A),
            ),
        ]);
        assert_eq!(parsed(&report)["not_run"][0]["contract_id"], Value::Null);

        // A contract known only from a run that could not be completed still
        // names the file it was read from.
        let report = report_of(&[
            errored(1, "2026-12-17T04:00:00Z"),
            refused(
                2,
                "2026-12-18T04:00:00Z",
                "remote host not confirmed",
                Some(SHA_A),
            ),
        ]);
        assert_eq!(
            parsed(&report)["not_run"][0]["contract_id"],
            "invoice-roundtrip"
        );
    }

    #[test]
    fn long_series_are_cut_in_the_text_report_and_whole_in_the_json_report() {
        // 45 runs that alternate, so 44 changes.
        let runs: Vec<Value> = (0..45_u32)
            .map(|index| {
                let started_at = format!("2026-12-18T04:00:{index:02}Z");
                if index % 2 == 0 {
                    passed(index, &started_at)
                } else {
                    failed(index, &started_at)
                }
            })
            .collect();
        let report = report_of(&runs);
        let json = parsed(&report);
        assert_eq!(
            json["contracts"][0]["runs"].as_array().expect("runs").len(),
            45
        );
        assert_eq!(
            json["contracts"][0]["changes"]
                .as_array()
                .expect("changes")
                .len(),
            44
        );
        let text = report.text();
        assert_eq!(text.matches("  changed at ").count(), 20, "{text}");
        assert!(text.contains("  ... and 24 earlier change(s)\n"), "{text}");
        assert!(text.contains("    ... and 25 earlier run(s)\n"), "{text}");
        assert!(text.contains("    2026-12-18T04:00:44Z  passed\n"));
        assert!(text.contains("    2026-12-18T04:00:25Z  assertion_failed\n"));
        assert!(!text.contains("    2026-12-18T04:00:24Z  passed\n"));
        // Exactly twenty of each are shown whole.
        let report = report_of(&runs[..21]);
        let text = report.text();
        assert_eq!(text.matches("  changed at ").count(), 20);
        assert!(!text.contains("earlier change(s)"), "{text}");
        assert!(text.contains("    ... and 1 earlier run(s)\n"), "{text}");
        let report = report_of(&runs[..20]);
        assert!(!report.text().contains("earlier run(s)"));

        let refusals: Vec<Value> = (0..21_u32)
            .map(|index| {
                let started_at = format!("2026-12-18T05:00:{index:02}Z");
                refused(100 + index, &started_at, "invalid contract", None)
            })
            .collect();
        let text = report_of(&refusals).text();
        assert!(
            text.contains("\nnot run: 21 result(s) without a contract id"),
            "{text}"
        );
        assert!(text.contains("  ... and 1 earlier result(s)\n"), "{text}");
        assert!(!text.contains("2026-12-18T05:00:00Z"), "{text}");
        // Exactly twenty are shown whole.
        let text = report_of(&refusals[..20]).text();
        assert!(!text.contains("earlier result(s)"), "{text}");
        assert_eq!(text.matches("  invalid (invalid contract)\n").count(), 20);

        // The Markdown report cuts its lists the same way.
        let markdown = report_of(&runs).markdown();
        assert_eq!(markdown.matches("\n- `invoice-roundtrip`").count(), 20);
        assert!(markdown.contains("\n- ... and 24 earlier change(s)\n"));
        assert!(markdown.contains("at `2026-12-18T04:00:44Z`: `assertion_failed` -> `passed`"));
        assert!(
            !markdown.contains("at `2026-12-18T04:00:24Z`"),
            "{markdown}"
        );
        let markdown = report_of(&runs[..21]).markdown();
        assert!(!markdown.contains("earlier change(s)"), "{markdown}");
        let markdown = report_of(&refusals).markdown();
        assert_eq!(markdown.matches("\n- `2026-12-18T05:00:").count(), 20);
        assert!(
            markdown.ends_with("\n- ... and 1 earlier result(s)\n"),
            "{markdown}"
        );
        assert!(!markdown.contains("2026-12-18T05:00:00Z"), "{markdown}");
        assert!(
            !markdown.contains("| Contract |"),
            "no contract, so no table"
        );
    }

    #[test]
    fn the_markdown_report_has_a_row_for_each_series_and_lists_newest_first() {
        let mut remote = passed(7, "2026-12-18T07:00:00Z");
        remote["contract_id"] = json!("stripe-invoice-total");
        remote["contract_sha256"] = json!(SHA_B);
        remote["environment"] = json!("remote");
        remote["host"] = json!("api.stripe.com");
        let mut unanswered = errored(8, "2026-12-18T08:00:00Z");
        unanswered["contract_id"] = json!("never-answered");
        unanswered["contract_sha256"] = json!(SHA_B);
        // A second contract that changed between the two changes of the first.
        let mut other_before = failed(5, "2026-12-17T03:00:00Z");
        other_before["contract_id"] = json!("another-contract");
        other_before["contract_sha256"] = json!(SHA_B);
        let mut other_now = passed(6, "2026-12-17T12:00:00Z");
        other_now["contract_id"] = json!("another-contract");
        other_now["contract_sha256"] = json!(SHA_B);
        let report = report_of(&[
            passed(1, "2026-12-16T04:00:00Z"),
            failed(2, "2026-12-17T04:00:00Z"),
            passed(3, "2026-12-18T04:00:00Z"),
            errored(4, "2026-12-19T04:00:00Z"),
            other_before,
            other_now,
            remote,
            unanswered,
            refused(
                9,
                "2026-12-18T09:00:00Z",
                "live credential refused",
                Some(SHA_A),
            ),
            refused(10, "2026-12-18T10:00:00Z", "invalid contract", None),
        ]);
        let expected = "#### Run history\n\
            \n\
            10 result(s) read.\n\
            \n\
            | Contract | Environment | Runs | Latest run | Behavior now | Since |\n\
            | --- | --- | --- | --- | --- | --- |\n\
            | `another-contract` | `local-demo` | 2 | `passed` | `passed` \
            | `2026-12-17T12:00:00Z` |\n\
            | `invoice-roundtrip` | `local-demo` | 4 | `execution_error` (connection failed) \
            | `passed` | `2026-12-18T04:00:00Z` |\n\
            | `never-answered` | `local-demo` | 1 | `execution_error` (connection failed) \
            | no judged run |  |\n\
            | `stripe-invoice-total` | `remote`, `api.stripe.com` | 1 | `passed` | `passed` \
            | `2026-12-18T07:00:00Z` |\n\
            \n\
            Behavior changes between judged runs, newest first:\n\
            \n\
            - `invoice-roundtrip` (`local-demo`) at `2026-12-18T04:00:00Z`: `assertion_failed` \
            -> `passed` (previous judged run `2026-12-17T04:00:00Z`)\n\
            \x20 - step `retrieve`: `assertion_failed` -> `passed`\n\
            \x20   - assertion 2 (`json_equals_capture`): failed -> passed \
            (was: value differs from the expected value)\n\
            - `another-contract` (`local-demo`) at `2026-12-17T12:00:00Z`: `assertion_failed` \
            -> `passed` (previous judged run `2026-12-17T03:00:00Z`)\n\
            \x20 - step `retrieve`: `assertion_failed` -> `passed`\n\
            \x20   - assertion 2 (`json_equals_capture`): failed -> passed \
            (was: value differs from the expected value)\n\
            - `invoice-roundtrip` (`local-demo`) at `2026-12-17T04:00:00Z`: `passed` -> \
            `assertion_failed` (previous judged run `2026-12-16T04:00:00Z`)\n\
            \x20 - step `retrieve`: `passed` -> `assertion_failed`\n\
            \x20   - assertion 2 (`json_equals_capture`): passed -> failed \
            (value differs from the expected value)\n\
            \n\
            Results without a contract id (runs refused before they started), newest first:\n\
            \n\
            - `2026-12-18T10:00:00Z`: `invalid` (invalid contract)\n\
            - `2026-12-18T09:00:00Z`: `invalid` (live credential refused), same file as \
            contract `invoice-roundtrip`\n";
        assert_eq!(report.markdown(), expected);

        // Series without a change say so; an empty folder has only its count.
        let report = report_of(&[passed(1, "2026-12-16T04:00:00Z")]);
        assert!(report
            .markdown()
            .ends_with("\nNo behavior change between judged runs.\n"));
        let empty = analyze(Stored {
            entries: Vec::new(),
            skipped: 3,
            unread: 2,
        });
        let expected = "#### Run history\n\n0 result(s) read, 3 file(s) skipped, \
            2 older file(s) not read (limit 10000).\n";
        assert_eq!(empty.markdown(), expected);
    }

    #[test]
    fn markdown_repeats_only_plain_values_and_fixed_words() {
        // What a report takes from a file is a slug, a host name, a timestamp
        // or a fixed word. Anything else is not put into a code span.
        for plain in [
            "invoice-roundtrip",
            "api.stripe.com",
            "2026-12-18T04:00:00.25Z",
            "assertion_failed",
            "json_items_unique",
            "local-demo",
        ] {
            assert_eq!(code(plain), format!("`{plain}`"));
        }
        for odd in [
            "",
            "a`b",
            "a b",
            "a|b",
            "a\nb",
            "<b>",
            "[x](y)",
            "caf\u{e9}",
            "`",
            "a*b",
        ] {
            assert_eq!(code(odd), "`unrecognized`", "{odd:?}");
        }
        // The fixed words that stand outside a code span are letters, digits
        // and spaces: nothing in them is Markdown or HTML. The runner checks
        // the same for every reason of the result format
        // (`every_fixed_word_is_plain_text` in its `result` module).
        let plain = |text: &str| {
            let word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b' ';
            !text.is_empty() && text.bytes().all(word)
        };
        for word in [UNRECOGNIZED_REASON, NOT_EVALUATED, "passed", "failed"] {
            assert!(plain(word), "{word}");
        }
        for status in Status::ALL {
            assert_eq!(code(status.label()), format!("`{}`", status.label()));
        }
        assert_eq!(code(UNRECOGNIZED_OPERATOR), "`unrecognized`");
    }

    #[test]
    fn a_folder_with_more_files_than_the_limit_is_read_newest_first() {
        let dir = folder("limit");
        for number in 1..=5_u32 {
            let started_at = format!("2026-12-18T04:00:0{number}Z");
            let document = passed(number, &started_at).to_string();
            save(&dir, &started_at, &run_id(number), &document).expect("saved");
        }
        fs::write(dir.join("notes.txt"), b"not a result").expect("other file");
        let stored = read_newest(&dir, 3).expect("readable");
        assert_eq!(
            (stored.entries.len(), stored.skipped, stored.unread),
            (3, 0, 2)
        );
        let ids: Vec<&str> = stored.entries.iter().map(|e| e.run_id.as_str()).collect();
        assert_eq!(ids, [run_id(3), run_id(4), run_id(5)]);
        let report = analyze(stored);
        assert_eq!(parsed(&report)["files_not_read"], 2);
        let first = "history: 3 result(s) read, 2 older file(s) not read (limit 10000)\n";
        assert!(report.text().starts_with(first), "{}", report.text());
        let report = analyze(read_newest(&dir, 4).expect("readable"));
        let first = "history: 4 result(s) read, 1 older file(s) not read (limit 10000)\n";
        assert!(report.text().starts_with(first), "{}", report.text());
        let stored = read_newest(&dir, 5).expect("readable");
        assert_eq!((stored.entries.len(), stored.unread), (5, 0));
    }

    #[test]
    fn a_file_counts_only_under_the_name_of_the_result_it_holds() {
        let dir = folder("names");
        let put = |name: &str, document: &Value| {
            fs::write(dir.join(name), document.to_string()).expect("file");
        };
        let name = |started_at: &str, number: u32| {
            entry_name(started_at, &run_id(number)).expect("a name")
        };
        let counts = |limit: usize| {
            let stored = read_newest(&dir, limit).expect("readable");
            let ids: Vec<String> = stored.entries.iter().map(|e| e.run_id.clone()).collect();
            (ids, stored.skipped, stored.unread)
        };
        let five = passed(5, "2026-12-18T04:00:05Z");
        put(&name("2026-12-18T04:00:05Z", 5), &five);
        assert_eq!(counts(1), (vec![run_id(5)], 0, 0));

        // The same result under names that saving does not give. They are
        // counted and not opened: they are not a second run, and however
        // many there are and however they sort, they take no result's place.
        for other in ["0.json", "copy-of-run-5.json", "zzzz.json", "zzzy.json"] {
            put(other, &five);
        }
        fs::create_dir(dir.join("a-folder.json")).expect("folder");
        assert_eq!(counts(1), (vec![run_id(5)], 5, 0));

        // A name of the right form that is not the name of the result inside:
        // another time, or another run.
        put(&name("2026-12-18T04:00:09Z", 5), &five);
        put(&name("2026-12-18T04:00:05Z", 6), &five);
        put(&name("2026-12-18T03:00:00Z", 7), &five);
        assert_eq!(counts(10), (vec![run_id(5)], 8, 0));
        for wrong in [
            name("2026-12-18T04:00:09Z", 5),
            name("2026-12-18T04:00:05Z", 6),
            name("2026-12-18T03:00:00Z", 7),
        ] {
            fs::remove_file(dir.join(wrong)).expect("removed");
        }
        // A folder under a result's name is not opened.
        let folder_name = name("2026-12-18T04:00:08Z", 8);
        fs::create_dir(dir.join(&folder_name)).expect("folder");
        assert_eq!(counts(10), (vec![run_id(5)], 6, 0));
        fs::remove_dir(dir.join(&folder_name)).expect("removed");

        // One run id in two results, each under its own name: one run. The
        // result with the earlier time in its name is the one that counts.
        let again = passed(5, "2026-12-18T04:00:07Z");
        put(&name("2026-12-18T04:00:07Z", 5), &again);
        let stored = read_newest(&dir, 10).expect("readable");
        assert_eq!((stored.entries.len(), stored.skipped), (1, 6));
        assert_eq!(stored.entries[0].started_at, "2026-12-18T04:00:05Z");
        let report = analyze(stored);
        assert!(report
            .text()
            .starts_with("history: 1 result(s) read, 6 file(s) skipped\n"));
        // A start time written with other digits that mean the same time has
        // the same name.
        fs::remove_file(dir.join(name("2026-12-18T04:00:07Z", 5))).expect("removed");
        let padded = passed(9, "2026-12-18T04:00:09.500Z");
        put(&name("2026-12-18T04:00:09.5Z", 9), &padded);
        assert_eq!(counts(10), (vec![run_id(5), run_id(9)], 5, 0));
    }
}
