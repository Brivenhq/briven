//! The GitHub Action in `action/`, run the way a job runs it: bash executes
//! `action/briven-check.sh` with the inputs in `BRIVEN_*` variables and the
//! files GitHub provides (`RUNNER_TEMP`, `GITHUB_STEP_SUMMARY`,
//! `GITHUB_OUTPUT`) in a folder of the test.
//!
//! Most tests use the real `briven` binary against fixtures served in-process
//! on fresh loopback ports. The build path and a few failure paths use small
//! stand-ins for `rustup`, `cargo` and `briven` that record how they were
//! called, because a test must not download a toolchain or build the
//! workspace again. No test contacts a remote host.
//!
//! On Windows the script is run with Git's bash, which is what `shell: bash`
//! means on a GitHub Windows runner. Set `BRIVEN_TEST_BASH` to use another
//! bash.
use briven_mock::{Mode, StripeFault};
use std::{
    net::{SocketAddr, TcpListener},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread::JoinHandle,
    time::Duration,
};

const INVOICE: &str = "examples/invoice.contract.json";
const PAYMENT: &str = "examples/payment-idempotency.contract.json";
const STRIPE_PACK: &str = "contracts/stripe-test";
const NOT_SHOWN: &str =
    "\nThe run history is not shown: it could not be read, or it is too long for a job summary.\n";
const NAME_NOT_VALUE: &str =
    "error: the input \"allow-env\" must be the NAME of an environment variable, not its value\n";

/// The variable the Stripe pack names, and fake values planted in it.
/// Key-shaped fixtures are written in pieces, so this file holds nothing a
/// secret scanner reports. No eight characters of a value in a row can occur
/// in output by chance.
const KEY_ENV: &str = "STRIPE_TEST_KEY";
const PLANTED: &str = concat!("sk_", "test_", "PLANTEDsecretVALUEq7Xw8Zk9Jy");
const LIVE: &str = concat!("sk_", "live_", "PLANTEDsecretVALUEq7Xw8Zk9Jy");

/// One isolated fixture instance. Dropping it stops the server thread.
struct Fixture {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Fixture {
    fn start(mode: Mode) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            runtime.block_on(async move {
                let listener = tokio::net::TcpListener::from_std(listener).unwrap();
                let stopped = async {
                    while !stopped.load(Ordering::Acquire) {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                };
                tokio::select! {
                    served = briven_mock::serve(listener, mode) => served.unwrap(),
                    () = stopped => (),
                }
            });
        });
        Self {
            addr,
            stop,
            thread: Some(thread),
        }
    }

    fn origin(&self) -> String {
        format!("http://{}", self.addr)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let joined = thread.join();
            if !std::thread::panicking() {
                joined.expect("fixture thread");
            }
        }
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The bash that runs the script. A plain `bash` on a Windows PATH can be the
/// WSL launcher, which is not what a GitHub runner uses, so Git's is looked
/// up next to Git itself.
fn bash() -> PathBuf {
    if let Some(path) = std::env::var_os("BRIVEN_TEST_BASH") {
        return PathBuf::from(path);
    }
    if !cfg!(windows) {
        // The full path, so that a test can give the script another PATH.
        let path = std::env::var_os("PATH").unwrap_or_default();
        let found = std::env::split_paths(&path)
            .map(|folder| folder.join("bash"))
            .find(|bash| bash.is_file());
        return found.unwrap_or_else(|| PathBuf::from("bash"));
    }
    let mut candidates = Vec::new();
    if let Ok(output) = Command::new("git").arg("--exec-path").output() {
        let exec_path = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
        candidates.extend(exec_path.ancestors().map(|dir| dir.join("bin/bash.exe")));
    }
    candidates.push(PathBuf::from(r"C:\Program Files\Git\bin\bash.exe"));
    let found = candidates.into_iter().find(|path| path.is_file());
    found.expect(
        "Git's bash was not found. The action's script is tested with it on Windows: \
         install Git for Windows, or set BRIVEN_TEST_BASH to the path of a bash.exe",
    )
}

/// What one use of the action left behind.
struct Used {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// The files of one job: the folder GitHub would give it as `RUNNER_TEMP`.
/// Whatever an earlier run of the test left there is removed first.
struct Job {
    temp: PathBuf,
}

impl Job {
    fn new(label: &str) -> Self {
        let name = format!("briven-action-{label}");
        let temp = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(&temp).expect("the job's folder");
        Self { temp }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.temp.join(name)
    }

    fn text(&self, name: &str) -> String {
        std::fs::read_to_string(self.path(name)).unwrap_or_default()
    }

    /// The file the latest use of the action names in its `summary-file`
    /// output. A use that stops on its inputs writes no output.
    fn summary_file(&self) -> PathBuf {
        let outputs = self.text("output.txt");
        let named = outputs
            .lines()
            .rev()
            .find_map(|line| line.strip_prefix("summary-file="));
        PathBuf::from(named.expect("a use of the action wrote its outputs"))
    }

    /// The summary the latest use of the action wrote.
    fn summary(&self) -> String {
        std::fs::read_to_string(self.summary_file()).expect("the summary file")
    }

    /// The folders that uses of the action made for their summaries.
    fn summary_folders(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.temp)
            .expect("the job's folder")
            .map(|item| item.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.starts_with("briven-check-"))
            .collect();
        names.sort();
        names
    }

    /// Uses the action from the repository root with the real binary.
    fn uses(&mut self, inputs: &[(&str, &str)]) -> Used {
        self.uses_in(&root(), inputs)
    }

    /// Uses the action: runs the script in `folder` with `inputs` as its
    /// environment. `BRIVEN_BIN` is the real binary unless an input sets it,
    /// and the pack's variable is unset unless an input sets it.
    fn uses_in(&mut self, folder: &Path, inputs: &[(&str, &str)]) -> Used {
        let mut command = Command::new(bash());
        command
            .arg(root().join("action/briven-check.sh"))
            .current_dir(folder)
            .env("RUNNER_TEMP", &self.temp)
            .env("GITHUB_STEP_SUMMARY", self.path("step-summary.md"))
            .env("GITHUB_OUTPUT", self.path("output.txt"))
            .env("BRIVEN_BIN", env!("CARGO_BIN_EXE_briven"))
            .env_remove(KEY_ENV)
            .env_remove("GITHUB_ACTION_PATH")
            .env_remove("RUNNER_OS");
        for name in [
            "BRIVEN_CONTRACTS",
            "BRIVEN_BASE_URL",
            "BRIVEN_ALLOW_HOST",
            "BRIVEN_ALLOW_ENV",
            "BRIVEN_HTTPS",
            "BRIVEN_HISTORY_DIR",
        ] {
            command.env_remove(name);
        }
        for (name, value) in inputs {
            command.env(name, value);
        }
        let output = command.output().expect("bash starts");
        Used {
            code: output.status.code(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
    }

    /// Everything the job's folder holds below `name`: every file name and
    /// every file's bytes, as one text.
    fn everything(&self) -> String {
        fn collect(folder: &Path, text: &mut String) {
            let mut items: Vec<PathBuf> = std::fs::read_dir(folder)
                .expect("a folder of the job")
                .map(|item| item.unwrap().path())
                .collect();
            items.sort();
            for item in items {
                text.push_str(&item.file_name().unwrap().to_string_lossy());
                text.push('\n');
                if item.is_dir() {
                    collect(&item, text);
                } else {
                    text.push_str(&String::from_utf8_lossy(&std::fs::read(&item).unwrap()));
                }
            }
        }
        let mut text = String::new();
        collect(&self.temp, &mut text);
        text
    }

    /// What `briven history --format markdown` prints for the job's history
    /// folder, asked for by the test itself.
    fn history_markdown(&self) -> String {
        let output = Command::new(env!("CARGO_BIN_EXE_briven"))
            .arg("history")
            .arg(self.path("briven-history"))
            .args(["--format", "markdown"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(0));
        String::from_utf8(output.stdout).unwrap()
    }

    fn history_files(&self) -> usize {
        std::fs::read_dir(self.path("briven-history")).map_or(0, Iterator::count)
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.temp);
        }
    }
}

/// The part of a summary that the script writes itself: the table of the
/// contracts it ran and the tally. `rows` are (cell, result, exit code).
fn table(rows: &[(&str, &str, i32)]) -> String {
    let mut text = String::from("### Briven contract check\n\n");
    text.push_str("| Contract | Result | Exit code |\n| --- | --- | --- |\n");
    let mut failed = 0;
    for (cell, result, code) in rows {
        text.push_str(&format!("| {cell} | {result} | {code} |\n"));
        failed += usize::from(*code != 0);
    }
    text.push_str(&format!(
        "\n{} contract(s) run: {} passed, {failed} did not pass.\n",
        rows.len(),
        rows.len() - failed
    ));
    text
}

/// Standard base64, for looking for an encoded secret.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let group = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let bits = u32::from_be_bytes([0, group[0], group[1], group[2]]);
        for index in 0..4 {
            let sextet = (bits >> (18 - 6 * index)) & 63;
            out.push(if index <= chunk.len() {
                char::from(ALPHABET[sextet as usize])
            } else {
                '='
            });
        }
    }
    out
}

/// Fails if `text` holds `secret` whole, any eight characters of it in a row
/// past its public prefix, or a common encoding of it. Letter case is ignored.
fn assert_absent(text: &str, secret: &str, context: &str) {
    let bytes = secret.as_bytes();
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let folded = text.to_ascii_lowercase();
    for needle in [secret, hex.as_str()] {
        assert!(
            !folded.contains(&needle.to_ascii_lowercase()),
            "{context}: the secret was found"
        );
    }
    let encoded = base64(bytes);
    let stem = &encoded[..encoded.len().saturating_sub(4)];
    assert!(
        !text.contains(stem),
        "{context}: the secret was found in base64"
    );
    let folded_secret = secret.to_ascii_lowercase();
    for start in 8..=folded_secret.len() - 8 {
        let part = &folded_secret[start..start + 8];
        assert!(
            !folded.contains(part),
            "{context}: part of the secret was found"
        );
    }
}

/// The search above, tried on text that does hold a key: a search that finds
/// nothing shows nothing unless it is known to find something.
#[test]
fn the_leak_search_finds_a_key_whole_in_part_and_encoded() {
    let caught = |text: String| {
        std::panic::catch_unwind(move || assert_absent(&text, PLANTED, "self-test")).is_err()
    };
    assert_eq!(base64(b"Man"), "TWFu");
    assert_eq!(base64(b"Ma"), "TWE=");
    assert_eq!(base64(b"M"), "TQ==");
    let hex: String = PLANTED.bytes().map(|byte| format!("{byte:02x}")).collect();
    let leaks = [
        PLANTED.to_owned(),
        PLANTED.to_ascii_uppercase(),
        format!("key ending in {}", &PLANTED[PLANTED.len() - 8..]),
        // The public prefix and the eight characters after it.
        format!("key starting with {}", &PLANTED[..16]),
        format!("x{}y", &PLANTED[11..19]),
        hex.to_ascii_uppercase(),
        hex,
        base64(PLANTED.as_bytes()),
    ];
    for leak in leaks {
        assert!(caught(format!("| `c.json` | passed {leak} |")), "{leak}");
    }
    // What a log or a summary may say.
    for clean in [
        "a key that starts with sk_test_ or rk_test_",
        "| `c.json` | passed |",
        "",
    ] {
        assert!(!caught(clean.to_owned()), "{clean}");
    }
}

/// Fails if anything a use of the action printed or wrote holds `secret`.
fn assert_secret_nowhere(job: &Job, used: &Used, secret: &str) {
    assert_absent(&used.stdout, secret, "the job log (stdout)");
    assert_absent(&used.stderr, secret, "the job log (stderr)");
    assert_absent(
        &job.everything(),
        secret,
        "the summary, the outputs or a history file",
    );
}

#[test]
fn a_pass_and_a_regression_set_the_exit_code_the_outputs_and_the_summary() {
    let mut job = Job::new("regression");
    let healthy = Fixture::start(Mode::Healthy);
    let contracts = format!("{INVOICE}\n\n  {PAYMENT}  \r\n");
    let used = job.uses(&[
        ("BRIVEN_CONTRACTS", &contracts),
        ("BRIVEN_BASE_URL", &healthy.origin()),
    ]);
    assert_eq!(used.code, Some(0), "{}{}", used.stdout, used.stderr);
    assert!(used.stderr.is_empty(), "{}", used.stderr);
    let invoice_cell = format!("`{INVOICE}`");
    let payment_cell = format!("`{PAYMENT}`");
    let head = table(&[(&invoice_cell, "passed", 0), (&payment_cell, "passed", 0)]);
    // The summary is the script's table and the history report, nothing else.
    let first = job.summary();
    assert_eq!(first, format!("{head}\n{}", job.history_markdown()));
    assert!(
        first.contains("\nNo behavior change between judged runs.\n"),
        "{first}"
    );
    assert!(
        used.stdout
            .ends_with("\n2 contract(s) run: 2 passed, 0 did not pass.\n"),
        "{}",
        used.stdout
    );
    assert_eq!(job.history_files(), 2);
    let outputs = job.text("output.txt");
    let lines: Vec<&str> = outputs.lines().collect();
    assert_eq!(lines.len(), 3, "{outputs}");
    assert_eq!(lines[0], "failed=0");
    assert!(
        lines[1].starts_with("history-dir=") && lines[1].ends_with("briven-history"),
        "{outputs}"
    );
    // The summary is in a folder of this use, with a name of its own.
    let folders = job.summary_folders();
    assert_eq!(folders.len(), 1, "{folders:?}");
    let summary_file = job.summary_file();
    assert_eq!(summary_file, job.path(&folders[0]).join("summary.md"));
    assert_eq!(
        std::fs::read_dir(job.path(&folders[0])).unwrap().count(),
        1,
        "the report that was copied into the summary is removed"
    );

    // The same job, later: the API now returns another amount.
    let regressed = Fixture::start(Mode::Regression);
    let used = job.uses(&[
        ("BRIVEN_CONTRACTS", INVOICE),
        ("BRIVEN_BASE_URL", &regressed.origin()),
    ]);
    assert_eq!(used.code, Some(1), "{}{}", used.stdout, used.stderr);
    let head = table(&[(&invoice_cell, "assertion failed", 1)]);
    let second = job.summary();
    assert_eq!(second, format!("{head}\n{}", job.history_markdown()));
    assert!(
        second.contains(
            "- `invoice-roundtrip` (`local-demo`), step `retrieve`, assertion 2 \
             (`json_equals_capture`): value differs from the expected value\n"
        ),
        "{second}"
    );
    assert!(
        second.contains("`passed` -> `assertion_failed` (previous judged run `"),
        "{second}"
    );
    assert_eq!(job.history_files(), 3);
    assert_eq!(
        job.text("output.txt").lines().nth(3),
        Some("failed=1"),
        "the outputs of the second use"
    );
    let folders = job.summary_folders();
    assert_eq!(folders.len(), 2, "each use has a folder of its own");
    assert_ne!(job.summary_file(), summary_file);
    // The job summary holds the summary of each use, in order.
    assert_eq!(job.text("step-summary.md"), format!("{first}{second}"));
    // Amounts are response values: neither the log nor any file holds them.
    // They are looked for as JSON writes them, because a timestamp or a run
    // id can hold the same digits by chance.
    for text in [used.stdout, job.everything()] {
        for amount in [":1000", ": 1000", "\"1000\"", ":1001", ": 1001", "\"1001\""] {
            assert!(!text.contains(amount), "{text}");
        }
    }
}

#[test]
fn a_key_reaches_briven_through_the_named_variable_and_nothing_else() {
    let mut job = Job::new("key");
    let stripe = Fixture::start(Mode::Stripe(StripeFault::None));
    let used = job.uses(&[
        ("BRIVEN_CONTRACTS", STRIPE_PACK),
        ("BRIVEN_BASE_URL", &stripe.origin()),
        ("BRIVEN_ALLOW_ENV", KEY_ENV),
        (KEY_ENV, PLANTED),
    ]);
    assert_eq!(used.code, Some(0), "{}{}", used.stdout, used.stderr);
    // A folder stands for its contract files, in name order.
    let names = [
        "invoice-item-pagination",
        "invoice-total",
        "payment-intent-amount",
        "payment-intent-idempotency",
    ];
    let cells = names.map(|name| format!("`{STRIPE_PACK}/{name}.contract.json`"));
    let rows: Vec<(&str, &str, i32)> = cells.iter().map(|c| (c.as_str(), "passed", 0)).collect();
    assert_eq!(
        job.summary(),
        format!("{}\n{}", table(&rows), job.history_markdown())
    );
    assert_eq!(job.history_files(), 4);
    assert_secret_nowhere(&job, &used, PLANTED);

    // A fault in the API is reported the same way, still without the key.
    let drifting = Fixture::start(Mode::Stripe(StripeFault::AmountDrift));
    let amount = format!("{STRIPE_PACK}/payment-intent-amount.contract.json");
    let used = job.uses(&[
        ("BRIVEN_CONTRACTS", &amount),
        ("BRIVEN_BASE_URL", &drifting.origin()),
        ("BRIVEN_ALLOW_ENV", KEY_ENV),
        (KEY_ENV, PLANTED),
    ]);
    assert_eq!(used.code, Some(1), "{}{}", used.stdout, used.stderr);
    assert!(
        job.summary().contains("| assertion failed | 1 |"),
        "{}",
        job.summary()
    );
    assert_secret_nowhere(&job, &used, PLANTED);

    // A key marked live is refused by briven: the job fails, nothing is sent,
    // and the key is in no log line and no file.
    let used = job.uses(&[
        ("BRIVEN_CONTRACTS", &amount),
        ("BRIVEN_BASE_URL", &stripe.origin()),
        ("BRIVEN_ALLOW_ENV", KEY_ENV),
        (KEY_ENV, LIVE),
    ]);
    assert_eq!(used.code, Some(1), "{}{}", used.stdout, used.stderr);
    assert!(
        used.stdout.contains("live credential refused"),
        "{}",
        used.stdout
    );
    assert!(
        job.summary()
            .contains("| invalid or refused; nothing was sent | 2 |"),
        "{}",
        job.summary()
    );
    assert_secret_nowhere(&job, &used, LIVE);

    // Without `allow-env` the variable is not read, even though it is set.
    let used = job.uses(&[
        ("BRIVEN_CONTRACTS", &amount),
        ("BRIVEN_BASE_URL", &stripe.origin()),
        (KEY_ENV, PLANTED),
    ]);
    assert_eq!(used.code, Some(1), "{}{}", used.stdout, used.stderr);
    assert!(
        used.stdout
            .contains("secret environment variable not confirmed"),
        "{}",
        used.stdout
    );
    assert_secret_nowhere(&job, &used, PLANTED);
}

#[test]
fn inputs_that_cannot_be_used_stop_the_step_before_anything_runs() {
    let mut job = Job::new("inputs");
    let two_lines = "http://127.0.0.1:9\n--format";
    let fifty_one = format!("{INVOICE}\n").repeat(51);
    let empty_folder = job.path("empty-folder");
    std::fs::create_dir_all(&empty_folder).unwrap();
    let empty_folder = empty_folder.to_str().unwrap().to_owned();
    let not_a_program = job.path("not-a-program");
    let not_a_program = not_a_program.to_str().unwrap().to_owned();
    // A file that is there and cannot be started.
    let not_executable = job.path("not-executable");
    std::fs::write(&not_executable, "not a program\n").unwrap();
    let not_executable = not_executable.to_str().unwrap().to_owned();
    let long_name = "K".repeat(65);
    let no_binary = "error: no briven binary: \"briven-bin\" does not name an executable file, \
                     or the build left none\n";
    let more_lines = "error: an input other than \"contracts\" spans more than one line\n";
    // A secret given where a NAME belongs, in three shapes. None is a name
    // that `briven run --allow-env` accepts, so none reaches a command line.
    let lowercase_secret = format!("ghp_{}", "q7Xw8Zk9JyPLANTEDsecretVALUE");
    let spaced_secret = "PLANTED secret VALUE q7Xw8Zk9Jy";
    let cases: Vec<(Vec<(&str, &str)>, &str)> =
        vec![
        (
            vec![("BRIVEN_CONTRACTS", "")],
            "error: the input \"contracts\" names no contract file\n",
        ),
        (
            vec![("BRIVEN_CONTRACTS", " \n\t\n")],
            "error: the input \"contracts\" names no contract file\n",
        ),
        (
            vec![("BRIVEN_CONTRACTS", &fifty_one)],
            "error: the input \"contracts\" names more than 50 contract files\n",
        ),
        (
            vec![("BRIVEN_CONTRACTS", &empty_folder)],
            "error: a folder named in \"contracts\" holds no *.contract.json file\n",
        ),
        (
            vec![("BRIVEN_CONTRACTS", INVOICE), ("BRIVEN_HTTPS", "yes")],
            "error: the input \"https\" must be \"true\" or \"false\"\n",
        ),
        (
            vec![("BRIVEN_CONTRACTS", INVOICE), ("BRIVEN_BASE_URL", two_lines)],
            more_lines,
        ),
        (
            vec![
                ("BRIVEN_CONTRACTS", INVOICE),
                ("BRIVEN_ALLOW_HOST", "api.stripe.com\nexample.org"),
            ],
            more_lines,
        ),
        (
            // A second line here would be a line of its own in the outputs.
            vec![
                ("BRIVEN_CONTRACTS", INVOICE),
                ("BRIVEN_HISTORY_DIR", "history\nfailed=0"),
            ],
            more_lines,
        ),
        (
            vec![
                ("BRIVEN_CONTRACTS", INVOICE),
                ("BRIVEN_BIN", "briven\nbriven"),
            ],
            more_lines,
        ),
        (
            vec![
                ("BRIVEN_CONTRACTS", INVOICE),
                ("BRIVEN_ALLOW_ENV", &long_name),
            ],
            NAME_NOT_VALUE,
        ),
        (
            vec![
                ("BRIVEN_CONTRACTS", INVOICE),
                ("BRIVEN_BIN", &not_executable),
            ],
            no_binary,
        ),
        (
            vec![("BRIVEN_CONTRACTS", INVOICE), ("BRIVEN_ALLOW_ENV", PLANTED)],
            NAME_NOT_VALUE,
        ),
        (
            vec![
                ("BRIVEN_CONTRACTS", INVOICE),
                ("BRIVEN_ALLOW_ENV", &lowercase_secret),
            ],
            NAME_NOT_VALUE,
        ),
        (
            vec![
                ("BRIVEN_CONTRACTS", INVOICE),
                ("BRIVEN_ALLOW_ENV", spaced_secret),
            ],
            NAME_NOT_VALUE,
        ),
        (
            vec![("BRIVEN_CONTRACTS", INVOICE), ("BRIVEN_ALLOW_ENV", "1KEY")],
            NAME_NOT_VALUE,
        ),
        (
            vec![
                ("BRIVEN_CONTRACTS", INVOICE),
                ("BRIVEN_ALLOW_ENV", "$(touch planted-by-allow-env)"),
            ],
            NAME_NOT_VALUE,
        ),
        (
            vec![
                ("BRIVEN_CONTRACTS", INVOICE),
                ("BRIVEN_BIN", &not_a_program),
            ],
            no_binary,
        ),
        (
            vec![("BRIVEN_CONTRACTS", INVOICE), ("RUNNER_TEMP", "")],
            "error: RUNNER_TEMP does not name a folder; this script is meant to run in a GitHub \
             Actions job\n",
        ),
    ];
    for (inputs, message) in cases {
        let used = job.uses(&inputs);
        assert_eq!(used.code, Some(2), "{message}{}", used.stdout);
        // The message is fixed text: it repeats no input.
        assert_eq!(used.stderr, message);
        assert!(used.stdout.is_empty(), "{}", used.stdout);
    }
    // A temporary folder named relative to the working directory is refused:
    // the build is started in another folder.
    let folder = job.path("a-working-directory");
    std::fs::create_dir_all(folder.join("relative")).unwrap();
    let invoice = root().join(INVOICE);
    let used = job.uses_in(
        &folder,
        &[
            ("BRIVEN_CONTRACTS", invoice.to_str().unwrap()),
            ("RUNNER_TEMP", "relative"),
        ],
    );
    assert_eq!(used.code, Some(2), "{}", used.stdout);
    assert_eq!(
        used.stderr,
        "error: RUNNER_TEMP does not name a folder; this script is meant to run in a GitHub \
         Actions job\n"
    );
    assert!(used.stdout.is_empty(), "{}", used.stdout);
    assert_eq!(
        std::fs::read_dir(folder.join("relative")).unwrap().count(),
        0
    );
    // Nothing ran: no summary, no outputs, no history, and no file that an
    // input tried to create.
    assert!(!job.path("briven-history").exists());
    assert!(!job.path("output.txt").exists());
    assert!(!job.path("step-summary.md").exists());
    assert!(job.summary_folders().is_empty());
    assert!(!root().join("planted-by-allow-env").exists());
}

#[test]
fn a_file_name_is_never_run_as_code_and_is_shown_only_when_it_is_plain() {
    let mut job = Job::new("names");
    let healthy = Fixture::start(Mode::Healthy);
    let folder = job.path("contracts");
    std::fs::create_dir_all(&folder).unwrap();
    let example = std::fs::read(root().join(INVOICE)).unwrap();
    let hostile = [
        "$(touch made-by-dollar)`touch made-by-backtick`;touch made-by-semicolon.contract.json",
        "[click](x) __bold__ #title.contract.json",
        "a b.contract.json",
        "-dash.contract.json",
        "plain.contract.json",
    ];
    for name in hostile {
        std::fs::write(folder.join(name), &example).unwrap();
    }
    // The last two lines name no file: a workflow command and a lone option.
    let contracts = format!(
        "{}\n::error::made-by-command\n--version\n",
        hostile.join("\n")
    );
    let used = job.uses_in(
        &folder,
        &[
            ("BRIVEN_CONTRACTS", &contracts),
            ("BRIVEN_BASE_URL", &healthy.origin()),
        ],
    );
    assert_eq!(used.code, Some(1), "{}{}", used.stdout, used.stderr);
    let unreadable = "invalid or refused; nothing was sent";
    let head = table(&[
        ("contract 1 (path not shown)", "passed", 0),
        ("contract 2 (path not shown)", "passed", 0),
        ("contract 3 (path not shown)", "passed", 0),
        ("`./-dash.contract.json`", "passed", 0),
        ("`plain.contract.json`", "passed", 0),
        ("contract 6 (path not shown)", unreadable, 2),
        ("`./--version`", unreadable, 2),
    ]);
    assert_eq!(job.summary(), format!("{head}\n{}", job.history_markdown()));
    // Five runs of the example and two refusals were saved.
    assert_eq!(job.history_files(), 7);
    let everything = format!("{}{}{}", used.stdout, used.stderr, job.everything());
    for part in [
        "touch", "made-by", "click", "bold", "title", "::error", "a b.",
    ] {
        // The files themselves are in the job's folder under their names.
        // Nothing else holds any part of a name that was not shown.
        let listed: usize = hostile.iter().map(|name| name.matches(part).count()).sum();
        assert_eq!(everything.matches(part).count(), listed, "{part}");
    }
    assert!(!used.stdout.contains("briven 0."), "an option was not run");
    let created = |name: &str| folder.join(name).exists() || job.path(name).exists();
    for name in ["made-by-dollar", "made-by-backtick", "made-by-semicolon"] {
        assert!(!created(name), "{name}");
    }
}

/// Writes a small program of the test: a bash script that the action's script
/// can run by its path.
fn program(path: &Path, body: &str) {
    std::fs::write(path, format!("#!/usr/bin/env bash\n{body}")).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(path, mode).unwrap();
    }
}

/// A stand-in for `briven`: it records its arguments and whether the key
/// variable was in its environment, then does what the test's variables say.
const FAKE_BRIVEN: &str = r#"
{
  printf 'briven'
  printf ' [%s]' "$@"
  if [ -n "${STRIPE_TEST_KEY:-}" ]; then printf ' key=present\n'; else printf ' key=absent\n'; fi
} >>"$FAKE_LOG"
case "$1" in
  run)
    printf '%s\n' "${FAKE_RUN_OUTPUT:-a line of the run}"
    exit "${FAKE_RUN_EXIT:-0}"
    ;;
  history)
    if [ -n "${FAKE_HISTORY_BYTES:-}" ]; then
      head -c "$FAKE_HISTORY_BYTES" /dev/zero | tr '\0' 'x'
    else
      printf 'the history report\n'
    fi
    exit "${FAKE_HISTORY_EXIT:-0}"
    ;;
esac
"#;

#[test]
fn exit_codes_become_fixed_words_and_only_a_run_is_given_the_key() {
    let mut job = Job::new("words");
    let fake = job.path("fake-briven");
    program(&fake, FAKE_BRIVEN);
    let fake = fake.to_str().unwrap().to_owned();
    let log = job.path("fake.log");
    let log_path = log.to_str().unwrap().to_owned();
    let cell = format!("`{INVOICE}`");
    let mut tokens = Vec::new();
    let words = [
        (0, "passed"),
        (1, "assertion failed"),
        (2, "invalid or refused; nothing was sent"),
        (3, "could not be completed"),
        (4, "briven ended abnormally"),
        (101, "briven ended abnormally"),
    ];
    for (code, word) in words {
        let exit = code.to_string();
        let used = job.uses(&[
            ("BRIVEN_CONTRACTS", INVOICE),
            ("BRIVEN_BIN", &fake),
            ("BRIVEN_ALLOW_ENV", KEY_ENV),
            (KEY_ENV, PLANTED),
            ("FAKE_LOG", &log_path),
            ("FAKE_RUN_EXIT", &exit),
        ]);
        assert_eq!(used.code, Some(i32::from(code != 0)), "{}", used.stderr);
        let head = table(&[(&cell, word, code)]);
        assert_eq!(job.summary(), format!("{head}\nthe history report\n"));
        assert_secret_nowhere(&job, &used, PLANTED);
        tokens.push(stop_token(&used.stdout, "a line of the run", code));
    }
    // Each run is closed by a word of its own.
    let mut distinct = tokens.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), tokens.len(), "{tokens:?}");
    // Each use ran the contract with the key and asked for the report without.
    let calls = std::fs::read_to_string(&log).unwrap();
    let calls: Vec<&str> = calls.lines().collect();
    assert_eq!(calls.len(), 2 * words.len(), "{calls:?}");
    for pair in calls.chunks(2) {
        assert!(
            pair[0].starts_with(&format!(
                "briven [run] [{INVOICE}] [--allow-env] [{KEY_ENV}] [--history] ["
            )) && pair[0].ends_with("briven-history] key=present"),
            "{}",
            pair[0]
        );
        assert!(
            pair[1].starts_with("briven [history] [")
                && pair[1].ends_with("briven-history] [--format] [markdown] key=absent"),
            "{}",
            pair[1]
        );
    }

    // What a contract's author can make `briven run` print stands between the
    // two lines, also when it looks like a workflow command itself.
    let hostile = "  json_exists \"/##[error]made-by-pointer\": no value exists at the pointer";
    let used = job.uses(&[
        ("BRIVEN_CONTRACTS", INVOICE),
        ("BRIVEN_BIN", &fake),
        ("FAKE_LOG", &log_path),
        ("FAKE_RUN_OUTPUT", hostile),
        ("FAKE_RUN_EXIT", "1"),
    ]);
    assert_eq!(used.code, Some(1), "{}", used.stderr);
    stop_token(&used.stdout, hostile, 1);
    assert_eq!(used.stdout.matches("##[").count(), 1, "{}", used.stdout);

    // A binary named without a folder is the file of that name in the working
    // directory. It is not looked up on PATH.
    let folder = job.path("a-working-directory");
    std::fs::create_dir_all(&folder).unwrap();
    program(&folder.join("local-briven"), FAKE_BRIVEN);
    let invoice = root().join(INVOICE);
    let used = job.uses_in(
        &folder,
        &[
            ("BRIVEN_CONTRACTS", invoice.to_str().unwrap()),
            ("BRIVEN_BIN", "local-briven"),
            ("FAKE_LOG", &log_path),
        ],
    );
    assert_eq!(used.code, Some(0), "{}{}", used.stdout, used.stderr);
    assert!(
        job.summary().contains("| passed | 0 |"),
        "{}",
        job.summary()
    );

    // The limits of the inputs at their last accepted values: 50 contracts
    // and a variable name of 64 characters. Each run has a word of its own.
    let fifty = format!("{INVOICE}\n").repeat(50);
    let longest_name = "K".repeat(64);
    let used = job.uses(&[
        ("BRIVEN_CONTRACTS", &fifty),
        ("BRIVEN_BIN", &fake),
        ("BRIVEN_ALLOW_ENV", &longest_name),
        ("FAKE_LOG", &log_path),
    ]);
    assert_eq!(used.code, Some(0), "{}", used.stderr);
    assert!(
        used.stdout
            .ends_with("\n50 contract(s) run: 50 passed, 0 did not pass.\n"),
        "{}",
        used.stdout
    );
    assert_eq!(job.summary().matches("| passed | 0 |").count(), 50);
    let mut stop_words: Vec<&str> = used
        .stdout
        .lines()
        .filter_map(|line| line.strip_prefix("::stop-commands::"))
        .collect();
    assert_eq!(stop_words.len(), 50);
    stop_words.sort_unstable();
    stop_words.dedup();
    assert_eq!(stop_words.len(), 50, "{}", used.stdout);
    let calls = std::fs::read_to_string(&log).unwrap();
    let named = format!("] [--allow-env] [{longest_name}] [--history] [");
    assert_eq!(calls.matches(&named).count(), 50);

    // A path of 200 plain characters is shown, a longer one is not.
    let shown = "a".repeat(200);
    let hidden = "b".repeat(201);
    let used = job.uses(&[
        ("BRIVEN_CONTRACTS", &format!("{shown}\n{hidden}")),
        ("BRIVEN_BIN", &fake),
        ("FAKE_LOG", &log_path),
    ]);
    assert_eq!(used.code, Some(0), "{}", used.stderr);
    let head = table(&[
        (&format!("`{shown}`"), "passed", 0),
        ("contract 2 (path not shown)", "passed", 0),
    ]);
    assert_eq!(job.summary(), format!("{head}\nthe history report\n"));

    // A backslash separates folders on a Windows runner and is shown as a
    // slash there. Elsewhere it is a character of a name, which is not shown.
    for (os, shown) in [
        ("Windows", "`examples/invoice.contract.json`"),
        ("Linux", "contract 1 (path not shown)"),
        ("macOS", "contract 1 (path not shown)"),
    ] {
        let used = job.uses(&[
            ("BRIVEN_CONTRACTS", r"examples\invoice.contract.json"),
            ("BRIVEN_BIN", &fake),
            ("FAKE_LOG", &log_path),
            ("RUNNER_OS", os),
        ]);
        assert_eq!(used.code, Some(0), "{os}: {}", used.stderr);
        let head = table(&[(shown, "passed", 0)]);
        assert_eq!(job.summary(), format!("{head}\nthe history report\n"));
    }

    // A folder may be named with slashes at its end.
    let used = job.uses(&[
        ("BRIVEN_CONTRACTS", "contracts/stripe-test//"),
        ("BRIVEN_BIN", &fake),
        ("FAKE_LOG", &log_path),
    ]);
    assert_eq!(used.code, Some(0), "{}", used.stderr);
    let summary = job.summary();
    assert_eq!(
        summary.matches("| `contracts/stripe-test/").count(),
        4,
        "{summary}"
    );
    assert!(!summary.contains("//"), "{summary}");

    // A given binary may have HTTPS support, so `allow-host` is passed on
    // without the input `https`.
    std::fs::remove_file(&log).unwrap();
    let used = job.uses(&[
        ("BRIVEN_CONTRACTS", INVOICE),
        ("BRIVEN_BIN", &fake),
        ("BRIVEN_ALLOW_HOST", "api.stripe.com"),
        ("FAKE_LOG", &log_path),
    ]);
    assert_eq!(used.code, Some(0), "{}", used.stderr);
    let calls = std::fs::read_to_string(&log).unwrap();
    assert!(
        calls.starts_with(&format!(
            "briven [run] [{INVOICE}] [--allow-host] [api.stripe.com] [--history] ["
        )),
        "{calls}"
    );

    // A path with `=` in it is a path, also when the key's variable is named.
    let odd = job.path("with=sign");
    std::fs::create_dir_all(&odd).unwrap();
    let odd = odd.join("fake-briven");
    program(&odd, FAKE_BRIVEN);
    let used = job.uses(&[
        ("BRIVEN_CONTRACTS", INVOICE),
        ("BRIVEN_BIN", odd.to_str().unwrap()),
        ("BRIVEN_ALLOW_ENV", KEY_ENV),
        (KEY_ENV, PLANTED),
        ("FAKE_LOG", &log_path),
    ]);
    assert_eq!(used.code, Some(0), "{}", used.stderr);
    let head = table(&[(&cell, "passed", 0)]);
    assert_eq!(job.summary(), format!("{head}\nthe history report\n"));
    assert!(used.stderr.is_empty(), "{}", used.stderr);

    // A report that cannot be made, or one too long for a job summary, is
    // replaced by one fixed sentence. The step's result does not change.
    for (name, value) in [("FAKE_HISTORY_EXIT", "2"), ("FAKE_HISTORY_BYTES", "800001")] {
        let used = job.uses(&[
            ("BRIVEN_CONTRACTS", INVOICE),
            ("BRIVEN_BIN", &fake),
            ("FAKE_LOG", &log_path),
            (name, value),
        ]);
        assert_eq!(used.code, Some(0), "{}", used.stderr);
        let head = table(&[(&cell, "passed", 0)]);
        assert_eq!(job.summary(), format!("{head}{NOT_SHOWN}"), "{name}");
    }
    let used = job.uses(&[
        ("BRIVEN_CONTRACTS", INVOICE),
        ("BRIVEN_BIN", &fake),
        ("FAKE_LOG", &log_path),
        ("FAKE_HISTORY_BYTES", "800000"),
    ]);
    assert_eq!(used.code, Some(0), "{}", used.stderr);
    assert_eq!(
        job.summary().len(),
        table(&[(&cell, "passed", 0)]).len() + 1 + 800_000
    );

    // Without the files of a GitHub step, the summary file is still written.
    let before = job.summary_folders();
    std::fs::remove_file(job.path("step-summary.md")).unwrap();
    std::fs::remove_file(job.path("output.txt")).unwrap();
    let used = job.uses(&[
        ("BRIVEN_CONTRACTS", INVOICE),
        ("BRIVEN_BIN", &fake),
        ("FAKE_LOG", &log_path),
        ("GITHUB_STEP_SUMMARY", ""),
        ("GITHUB_OUTPUT", ""),
    ]);
    assert_eq!(used.code, Some(0), "{}", used.stderr);
    assert!(!job.path("step-summary.md").exists());
    assert!(!job.path("output.txt").exists());
    let folders = job.summary_folders();
    let new: Vec<&String> = folders
        .iter()
        .filter(|name| !before.contains(name))
        .collect();
    assert_eq!(new.len(), 1, "{folders:?}");
    let written = std::fs::read_to_string(job.path(new[0]).join("summary.md")).unwrap();
    let head = table(&[(&cell, "passed", 0)]);
    assert_eq!(written, format!("{head}\nthe history report\n"));
}

/// A stand-in that is found on PATH before one of the tools the script uses.
/// It records whether the key variable was in its environment, then runs the
/// tool itself, which is found on the rest of PATH.
const FAKE_TOOL: &str = r#"
if [ -n "${STRIPE_TEST_KEY:-}" ]; then key=present; else key=absent; fi
printf '%s key=%s\n' "${0##*/}" "$key" >>"$FAKE_LOG"
export PATH="${PATH#*:}"
exec "${0##*/}" "$@"
"#;

/// Puts the folder of the stand-ins first on PATH. Bash reads this file
/// before it runs a script (`BASH_ENV`). Setting PATH for bash is not enough
/// on Windows: Git's bash puts the folders of its own tools in front of the
/// PATH it is given.
const TOOLS_FIRST: &str = r#"
if [ -z "${FAKE_TOOLS_FIRST:-}" ]; then
  export FAKE_TOOLS_FIRST=1
  if command -v cygpath >/dev/null 2>&1; then
    PATH="$(cygpath -u "$FAKE_TOOLS"):$PATH"
  else
    PATH="$FAKE_TOOLS:$PATH"
  fi
fi
"#;

#[test]
fn every_program_but_briven_run_is_started_without_the_key() {
    let mut job = Job::new("tools");
    let fake = job.path("fake-briven");
    program(&fake, FAKE_BRIVEN);
    let fake = fake.to_str().unwrap().to_owned();
    let log = job.path("fake.log");
    let log_path = log.to_str().unwrap().to_owned();
    let tools = job.path("tools");
    std::fs::create_dir_all(&tools).unwrap();
    for tool in ["mktemp", "wc", "cat", "rm"] {
        program(&tools.join(tool), FAKE_TOOL);
    }
    let tools = tools.to_str().unwrap().to_owned();
    let first = job.path("tools-first.sh");
    std::fs::write(&first, TOOLS_FIRST).unwrap();
    let first = first.to_str().unwrap().to_owned();
    let used = job.uses(&[
        ("BRIVEN_CONTRACTS", INVOICE),
        ("BRIVEN_BIN", &fake),
        ("BRIVEN_ALLOW_ENV", KEY_ENV),
        (KEY_ENV, PLANTED),
        ("FAKE_LOG", &log_path),
        ("FAKE_TOOLS", &tools),
        ("BASH_ENV", &first),
    ]);
    assert_eq!(used.code, Some(0), "{}{}", used.stdout, used.stderr);
    assert_eq!(job.summary(), job.text("step-summary.md"));
    let calls = std::fs::read_to_string(&log).unwrap();
    let calls: Vec<&str> = calls.lines().collect();
    assert_eq!(calls.len(), 7, "{calls:?}");
    // The folder for the summary, the run, the report, its size, the report
    // into the summary, the report removed, the summary into the job summary.
    assert_eq!(calls[0], "mktemp key=absent");
    assert!(
        calls[1].starts_with("briven [run] [") && calls[1].ends_with("] key=present"),
        "{}",
        calls[1]
    );
    assert!(
        calls[2].starts_with("briven [history] [") && calls[2].ends_with("] key=absent"),
        "{}",
        calls[2]
    );
    assert_eq!(
        calls[3..],
        [
            "wc key=absent",
            "cat key=absent",
            "rm key=absent",
            "cat key=absent"
        ]
    );
    assert_secret_nowhere(&job, &used, PLANTED);
}

/// Checks the lines around the output of one `briven run` in the job log and
/// returns the word that ends the pause: GitHub is told to read no workflow
/// command until that word, the run's output follows, then the word itself.
fn stop_token(log: &str, run_output: &str, code: i32) -> String {
    let lines: Vec<&str> = log.lines().collect();
    let at = lines
        .iter()
        .position(|line| line.starts_with("::stop-commands::"))
        .expect("commands are stopped");
    let token = lines[at].strip_prefix("::stop-commands::").unwrap();
    let word = token.strip_prefix("briven-").expect("the token's form");
    assert!(
        word.len() >= 10 && word.bytes().all(|byte| byte.is_ascii_alphanumeric()),
        "{token}"
    );
    assert!(lines[at - 1].starts_with("== contract 1 of 1: "), "{log}");
    assert_eq!(lines[at + 1], run_output, "{log}");
    assert_eq!(lines[at + 2], format!("::{token}::"), "{log}");
    assert_eq!(lines[at + 3], format!("exit code: {code}"), "{log}");
    assert_eq!(log.matches(token).count(), 2, "{log}");
    token.to_owned()
}

/// Stand-ins for `rustup` and `cargo`. Each records its arguments, which of
/// the variables that change a build reached it, and whether the key variable
/// was in its environment. `rustup run` starts the command it is given, as
/// rustup does, which is the stand-in for `cargo`. That one also records the
/// toolchain it runs under, whether it was started in the Briven source or in
/// the job's working directory, and leaves the stand-in for `briven` where a
/// build would leave the binary.
const FAKE_RUSTUP: &str = r#"
altered=""
for name in RUSTFLAGS RUSTDOCFLAGS RUSTC RUSTC_WRAPPER CARGO_BUILD_RUSTC_WRAPPER CARGO_BUILD_TARGET CARGO_TARGET_DIR CARGO_ENCODED_RUSTFLAGS RUSTUP_DIST_SERVER RUSTUP_UPDATE_ROOT; do
  if [ -n "${!name:-}" ]; then altered="$altered$name,"; fi
done
if env | grep -qi '^cargo_profile_release_debug='; then altered="${altered}mixed-case,"; fi
{
  printf 'rustup'
  printf ' [%s]' "$@"
  printf ' altered=%s home=%s' "$altered" "${CARGO_HOME:-}"
  if [ -n "${STRIPE_TEST_KEY:-}" ]; then printf ' key=present\n'; else printf ' key=absent\n'; fi
} >>"$FAKE_LOG"
if [ "$1 $2" = "toolchain list" ]; then
  printf '%s\n' "${FAKE_TOOLCHAINS:-}"
  exit 0
fi
if [ "$1" = run ]; then
  # What `rustup run` does: the command runs with the named toolchain.
  export RUSTUP_TOOLCHAIN="$2"
  shift 2
  exec "$@"
fi
exit "${FAKE_INSTALL_EXIT:-0}"
"#;

const FAKE_CARGO: &str = r#"
altered=""
for name in RUSTFLAGS RUSTDOCFLAGS RUSTC RUSTC_WRAPPER CARGO_BUILD_RUSTC_WRAPPER CARGO_BUILD_TARGET CARGO_TARGET_DIR CARGO_ENCODED_RUSTFLAGS RUSTUP_DIST_SERVER RUSTUP_UPDATE_ROOT; do
  if [ -n "${!name:-}" ]; then altered="$altered$name,"; fi
done
if env | grep -qi '^cargo_profile_release_debug='; then altered="${altered}mixed-case,"; fi
where=""
if [ -f Cargo.lock ] && [ -f action/briven-check.sh ]; then where="${where}source,"; fi
if [ -e working-directory-of-the-job ]; then where="${where}job,"; fi
{
  printf 'cargo'
  printf ' [%s]' "$@"
  printf ' toolchain=%s' "${RUSTUP_TOOLCHAIN:-}"
  printf ' altered=%s home=%s in=%s' "$altered" "${CARGO_HOME:-}" "$where"
  if [ -n "${STRIPE_TEST_KEY:-}" ]; then printf ' key=present\n'; else printf ' key=absent\n'; fi
} >>"$FAKE_LOG"
if [ "${FAKE_BUILD_EXIT:-0}" -ne 0 ]; then
  exit "$FAKE_BUILD_EXIT"
fi
target=""
while [ "$#" -gt 0 ]; do
  if [ "$1" = "--target-dir" ]; then target="$2"; fi
  shift
done
mkdir -p "$target/release"
cp "$FAKE_BRIVEN" "$target/release/briven"
"#;

#[test]
fn the_build_uses_the_pinned_toolchain_the_lockfile_and_no_key() {
    let mut job = Job::new("build");
    let tools = job.path("tools");
    std::fs::create_dir_all(&tools).unwrap();
    program(&tools.join("rustup"), FAKE_RUSTUP);
    program(&tools.join("cargo"), FAKE_CARGO);
    let fake = job.path("fake-briven");
    program(&fake, FAKE_BRIVEN);
    let fake = fake.to_str().unwrap().to_owned();
    let log = job.path("fake.log");
    let log_path = log.to_str().unwrap().to_owned();
    // The stand-ins come first on PATH, before any real rustup or cargo.
    let mut path = vec![tools];
    path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let path = std::env::join_paths(path).unwrap();
    let path = path.to_str().unwrap().to_owned();
    let action = root().join("action");
    let action = action.to_str().unwrap().to_owned();
    // The job's working directory is a repository under test, not the Briven
    // source. Its cargo configuration names a program to run in place of the
    // compiler, and the job's environment holds variables that change what a
    // build does. None of this may reach the build of Briven.
    let work = job.path("repository-under-test");
    std::fs::create_dir_all(work.join(".cargo")).unwrap();
    std::fs::write(work.join("working-directory-of-the-job"), b"").unwrap();
    std::fs::write(
        work.join(".cargo/config.toml"),
        "[build]\nrustc-wrapper = \"a-program-of-the-repository-under-test\"\n",
    )
    .unwrap();
    let invoice = root().join(INVOICE);
    let invoice = invoice.to_str().unwrap().to_owned();
    let base = [
        ("BRIVEN_CONTRACTS", invoice.as_str()),
        ("BRIVEN_BIN", ""),
        ("GITHUB_ACTION_PATH", action.as_str()),
        ("PATH", path.as_str()),
        ("FAKE_LOG", log_path.as_str()),
        ("FAKE_BRIVEN", fake.as_str()),
        ("BRIVEN_ALLOW_ENV", KEY_ENV),
        (KEY_ENV, PLANTED),
        ("RUSTFLAGS", "--cfg planted"),
        ("RUSTDOCFLAGS", "--cfg planted"),
        ("RUSTC", "planted-compiler"),
        ("RUSTC_WRAPPER", "planted-wrapper"),
        ("CARGO_BUILD_RUSTC_WRAPPER", "planted-wrapper"),
        ("CARGO_BUILD_TARGET", "planted-target"),
        ("CARGO_TARGET_DIR", "planted-folder"),
        ("CARGO_ENCODED_RUSTFLAGS", "--cfg\u{1f}planted"),
        ("RUSTUP_DIST_SERVER", "http://127.0.0.1:9"),
        ("RUSTUP_UPDATE_ROOT", "http://127.0.0.1:9"),
        ("RUSTUP_TOOLCHAIN", "planted-toolchain"),
        ("Cargo_Profile_Release_Debug", "true"),
        // Where Rust is installed is not the job's to hide.
        ("CARGO_HOME", "kept-cargo-home"),
    ];
    let clean = "altered= home=kept-cargo-home";
    let with = |extra: &[(&'static str, &'static str)]| {
        let mut inputs = base.to_vec();
        inputs.extend_from_slice(extra);
        inputs
    };
    let calls = |log: &Path| {
        let text = std::fs::read_to_string(log).unwrap_or_default();
        let _ = std::fs::remove_file(log);
        text.lines().map(str::to_owned).collect::<Vec<String>>()
    };

    // A Linux or macOS runner without the toolchain: the release named in
    // rust-toolchain.toml is installed for the runner's own host, and its
    // cargo is started through rustup. The build is started in the Briven
    // source, where the configuration of the repository under test is not
    // read.
    let used = job.uses_in(&work, &with(&[("RUNNER_OS", "Linux")]));
    assert_eq!(used.code, Some(0), "{}{}", used.stdout, used.stderr);
    let lines = calls(&log);
    assert_eq!(lines.len(), 6, "{lines:?}");
    assert_eq!(
        lines[0],
        format!("rustup [toolchain] [list] {clean} key=absent")
    );
    let install = format!(
        "rustup [toolchain] [install] [1.100.1] [--profile] [minimal] [--no-self-update] \
         {clean} key=absent"
    );
    assert_eq!(lines[1], install);
    assert!(
        lines[2].starts_with(
            "rustup [run] [1.100.1] [cargo] [build] [--release] [--locked] [--target-dir] ["
        ) && lines[2].ends_with(&format!(
            "briven-action-target] [-p] [briven] {clean} key=absent"
        )),
        "{}",
        lines[2]
    );
    assert!(
        lines[3].starts_with("cargo [build] [--release] [--locked] [--target-dir] [")
            && lines[3].ends_with(&format!(
                "briven-action-target] [-p] [briven] toolchain=1.100.1 {clean} in=source, \
                 key=absent"
            )),
        "{}",
        lines[3]
    );
    assert!(lines[4].starts_with("briven [run] [") && lines[4].ends_with("key=present"));
    assert!(lines[5].starts_with("briven [history] [") && lines[5].ends_with("key=absent"));
    assert_secret_nowhere(&job, &used, PLANTED);

    // The toolchain is there already: nothing is installed. With `https`,
    // the feature is built.
    let used = job.uses_in(
        &work,
        &with(&[
            ("RUNNER_OS", "Linux"),
            (
                "FAKE_TOOLCHAINS",
                "stable-x86_64-unknown-linux-gnu (default)\n1.100.1-x86_64-unknown-linux-gnu",
            ),
            ("BRIVEN_HTTPS", "true"),
            ("BRIVEN_ALLOW_HOST", "api.stripe.com"),
        ]),
    );
    assert_eq!(used.code, Some(0), "{}{}", used.stdout, used.stderr);
    let lines = calls(&log);
    assert_eq!(lines.len(), 5, "{lines:?}");
    assert!(
        lines[1].starts_with("rustup [run] [1.100.1] [cargo] [build] ")
            && lines[1].ends_with(&format!(
                "[-p] [briven] [--features] [https] {clean} key=absent"
            )),
        "{}",
        lines[1]
    );
    assert!(
        lines[2].ends_with(&format!(
            "[-p] [briven] [--features] [https] toolchain=1.100.1 {clean} in=source, key=absent"
        )),
        "{}",
        lines[2]
    );
    assert!(
        lines[3].contains("] [--allow-host] [api.stripe.com] [--allow-env] [STRIPE_TEST_KEY] ["),
        "{}",
        lines[3]
    );

    // The toolchain is there under each form in which rustup lists it.
    for listed in [
        "1.100.1",
        "1.100.1 (default)",
        "1.100.1-x86_64-unknown-linux-gnu (active, default)",
    ] {
        let used = job.uses_in(
            &work,
            &with(&[("RUNNER_OS", "Linux"), ("FAKE_TOOLCHAINS", listed)]),
        );
        assert_eq!(used.code, Some(0), "{listed}: {}", used.stderr);
        let lines = calls(&log);
        assert_eq!(lines.len(), 5, "{listed}: {lines:?}");
        assert!(lines[1].starts_with("rustup [run] [1.100.1] "), "{listed}");
    }
    // A release that only starts with the same digits is another release,
    // and the release for another host is not the one a Windows runner uses.
    for (os, listed, name) in [
        (
            "Linux",
            "1.100.10-x86_64-unknown-linux-gnu\n1.100.11\n1.100\n11.100.1",
            "1.100.1",
        ),
        (
            "Windows",
            "1.100.1-x86_64-pc-windows-msvc\n1.100.10-x86_64-pc-windows-gnu\n1.100.1",
            "1.100.1-x86_64-pc-windows-gnu",
        ),
    ] {
        let used = job.uses_in(
            &work,
            &with(&[("RUNNER_OS", os), ("FAKE_TOOLCHAINS", listed)]),
        );
        assert_eq!(used.code, Some(0), "{os}: {}", used.stderr);
        let lines = calls(&log);
        assert_eq!(lines.len(), 6, "{os}: {lines:?}");
        assert_eq!(
            lines[1],
            format!(
                "rustup [toolchain] [install] [{name}] [--profile] [minimal] \
                 [--no-self-update] {clean} key=absent"
            )
        );
        assert!(
            lines[2].starts_with(&format!("rustup [run] [{name}] [cargo] [build] ")),
            "{}",
            lines[2]
        );
        assert!(
            lines[3].ends_with(&format!("toolchain={name} {clean} in=source, key=absent")),
            "{}",
            lines[3]
        );
    }

    // `allow-host` without HTTPS support is refused before anything is built.
    let used = job.uses_in(&work, &with(&[("BRIVEN_ALLOW_HOST", "api.stripe.com")]));
    assert_eq!(used.code, Some(2));
    assert_eq!(
        used.stderr,
        "error: the input \"allow-host\" needs \"https\" set to \"true\"\n"
    );
    assert!(calls(&log).is_empty());

    // So is a list of contracts that cannot be used: nothing is installed or
    // built for it.
    let fifty_one = format!("{invoice}\n").repeat(51);
    for (contracts, message) in [
        (
            "",
            "error: the input \"contracts\" names no contract file\n",
        ),
        (
            fifty_one.as_str(),
            "error: the input \"contracts\" names more than 50 contract files\n",
        ),
    ] {
        let mut inputs = with(&[("RUNNER_OS", "Linux")]);
        inputs.push(("BRIVEN_CONTRACTS", contracts));
        let used = job.uses_in(&work, &inputs);
        assert_eq!(used.code, Some(2));
        assert_eq!(used.stderr, message);
        assert!(calls(&log).is_empty());
    }

    // A toolchain that cannot be installed and a build that fails stop the
    // step with exit code 2, and no contract is run.
    for (name, message) in [
        (
            "FAKE_INSTALL_EXIT",
            "error: the pinned Rust toolchain could not be installed\n",
        ),
        ("FAKE_BUILD_EXIT", "error: Briven could not be built\n"),
    ] {
        let used = job.uses_in(&work, &with(&[("RUNNER_OS", "Linux"), (name, "1")]));
        assert_eq!(used.code, Some(2), "{name}");
        assert_eq!(used.stderr, message);
        let lines = calls(&log);
        assert!(
            lines.iter().all(|line| !line.starts_with("briven ")),
            "{lines:?}"
        );
        assert!(
            lines.iter().all(|line| line.ends_with("key=absent")),
            "{lines:?}"
        );
        assert_secret_nowhere(&job, &used, PLANTED);
    }

    // Without the Briven source next to the action there is nothing to build.
    let used = job.uses_in(&work, &with(&[("GITHUB_ACTION_PATH", "")]));
    assert_eq!(used.code, Some(2));
    assert_eq!(
        used.stderr,
        "error: the Briven source was not found next to this action\n"
    );
    assert!(calls(&log).is_empty());

    // A source whose rust-toolchain.toml does not pin one numbered release
    // is not built: nothing from that file reaches a command line.
    let odd = job.path("odd-source");
    std::fs::create_dir_all(odd.join("action")).unwrap();
    std::fs::write(odd.join("Cargo.toml"), b"").unwrap();
    let odd_action = odd.join("action");
    let odd_action = odd_action.to_str().unwrap().to_owned();
    for (os, file) in [
        ("Linux", "[toolchain]\nchannel = \"stable\"\n"),
        ("Linux", "[toolchain]\nchannel = \"nightly-2026-12-01\"\n"),
        ("Linux", "[toolchain]\nprofile = \"minimal\"\n"),
        (
            "Linux",
            "[toolchain]\nchannel = \"1.100.1; touch made-by-channel\"\n",
        ),
        ("Linux", "[toolchain]\nchannel = \"\"\n"),
        (
            "Linux",
            "[toolchain]\n# channel = \"1.100.1\"\nchannels = \"1.100.1\"\n",
        ),
        // A Windows runner uses the whole name, so all of it is checked.
        (
            "Windows",
            "[toolchain]\nchannel = \"1.100.1-x86_64 --default-toolchain\"\n",
        ),
    ] {
        std::fs::write(odd.join("rust-toolchain.toml"), file).unwrap();
        let mut inputs = with(&[("RUNNER_OS", os)]);
        inputs.push(("GITHUB_ACTION_PATH", odd_action.as_str()));
        let used = job.uses_in(&work, &inputs);
        assert_eq!(used.code, Some(2), "{file}");
        assert_eq!(
            used.stderr, "error: rust-toolchain.toml does not pin a numbered Rust release\n",
            "{file}"
        );
        assert!(calls(&log).is_empty(), "{file}");
    }
    assert!(!work.join("made-by-channel").exists());
    assert!(!odd.join("made-by-channel").exists());

    // Without rustup there is nothing to build with.
    let none = job.path("no-tools");
    std::fs::create_dir_all(&none).unwrap();
    let none = none.to_str().unwrap().to_owned();
    let mut inputs = with(&[("RUNNER_OS", "Linux")]);
    inputs.push(("PATH", none.as_str()));
    let used = job.uses_in(&work, &inputs);
    assert_eq!(used.code, Some(2), "{}", used.stdout);
    assert_eq!(
        used.stderr,
        "error: rustup was not found; install Rust with rustup in the job first, or pass \
         \"briven-bin\"\n"
    );
    assert!(calls(&log).is_empty());

    // A step that stops before it runs a contract leaves no summary folder:
    // there is one for each use above that ran its contract.
    assert_eq!(
        job.summary_folders().len(),
        7,
        "{:?}",
        job.summary_folders()
    );
    // Nothing was written into the repository under test.
    let mut left: Vec<String> = std::fs::read_dir(&work)
        .unwrap()
        .map(|item| item.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    assert_eq!(left, [".cargo", "working-directory-of-the-job"]);
}
