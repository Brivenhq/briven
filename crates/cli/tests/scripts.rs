//! The demo script of this platform, run as a user would run it, with the
//! binaries this test run built.
//!
//! The script must work for someone who has a Stripe key of their own in the
//! environment: it runs the pack with its own fake key against the local
//! mock, and never uses or prints theirs.
//!
//! The scripts take binaries from `<target>/debug`, so this file is compiled
//! for debug builds only. They need `briven-mock` next to `briven`, which
//! `cargo test --workspace` builds. This test never builds anything itself.
#![cfg(debug_assertions)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A key of the operator's own, marked live: `briven` refuses to send it, so
/// a script that handed it on could not pass. It is written in pieces so that
/// this file holds nothing a secret scanner reports.
const OPERATOR_KEY: &str = concat!("sk_", "live_", "OPERATORkeyVALUEq7Xw8Zk9Jy");
/// The fake key the scripts give to `briven`. Only the local mock accepts it.
const DEMO_KEY: &str = "sk_test_mock_briven_local_only";
const PASSED: &str = "demo passed: every scenario passes when healthy and is caught when regressed";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The target directory this test run built into, checked to hold both
/// binaries where the scripts look for them.
fn target_dir() -> PathBuf {
    let cli = Path::new(env!("CARGO_BIN_EXE_briven"));
    let profile = cli.parent().expect("profile directory");
    assert_eq!(
        profile.file_name().and_then(|name| name.to_str()),
        Some("debug"),
        "the demo scripts run binaries from <target>/debug"
    );
    let mock = profile.join(format!("briven-mock{}", std::env::consts::EXE_SUFFIX));
    assert!(
        mock.is_file(),
        "briven-mock is not built at {}: run `cargo build --locked -p briven-mock` or \
         `cargo test --workspace` first",
        mock.display()
    );
    profile.parent().expect("target directory").to_path_buf()
}

/// Runs the script without building, with `target` as Cargo's target
/// directory and the operator's key in the environment.
fn demo(target: &Path) -> Output {
    let mut command = if cfg!(windows) {
        let mut command = Command::new("powershell");
        command
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(root().join("scripts/demo.ps1"))
            .arg("-NoBuild");
        command
    } else {
        let mut command = Command::new("bash");
        command
            .arg(root().join("scripts/demo.sh"))
            .arg("--no-build");
        command
    };
    command
        .env("CARGO_TARGET_DIR", target)
        .env("STRIPE_TEST_KEY", OPERATOR_KEY);
    command.output().expect("the demo script starts")
}

fn printed(output: &Output) -> String {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    format!("{stdout}\n{stderr}")
}

/// Neither key, whole or as any eight characters in a row past the public
/// prefix, in any letter case.
fn assert_no_key(text: &str) {
    let folded = text.to_ascii_lowercase();
    for key in [OPERATOR_KEY, DEMO_KEY] {
        let key = key.to_ascii_lowercase();
        for start in 1..=key.len() - 8 {
            let part = &key[start..start + 8];
            assert!(!folded.contains(part), "the output holds part of a key");
        }
    }
}

#[test]
fn the_demo_script_never_uses_or_prints_a_key_from_the_environment() {
    let output = demo(&target_dir());
    let text = printed(&output);
    assert_eq!(output.status.code(), Some(0), "{text}");
    assert!(text.contains(PASSED), "{text}");
    // Seven scenarios, each passing when healthy and caught when regressed.
    assert_eq!(text.matches("as expected").count(), 7, "{text}");
    assert!(!text.contains("UNEXPECTED"), "{text}");
    // The pack ran with a key: with the operator's it would have been refused.
    assert_eq!(text.matches("--allow-env STRIPE_TEST_KEY").count(), 10);
    assert!(!text.contains("live credential refused"), "{text}");
    assert_no_key(&text);
}

#[test]
fn the_demo_script_takes_its_binaries_from_cargos_target_directory() {
    // A target directory with no binaries in it: nothing can be run, and the
    // binaries built in the default location are not used in its place.
    let empty = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("briven-demo-empty-target-{}", std::process::id()));
    std::fs::create_dir_all(&empty).expect("temporary directory");
    let output = demo(&empty);
    let text = printed(&output);
    std::fs::remove_dir_all(&empty).expect("temporary directory removed");
    assert_ne!(output.status.code(), Some(0), "{text}");
    assert!(text.contains("missing binary"), "{text}");
    assert!(
        !text.contains(PASSED) && !text.contains("exit code:"),
        "{text}"
    );
    assert_no_key(&text);
}
