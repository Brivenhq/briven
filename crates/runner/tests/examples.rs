//! The example contracts must hash identically on every platform.
//!
//! `contract_sha256` covers exact bytes, so a checkout that turns LF into CRLF
//! (for example Git with `core.autocrlf=true` on Windows) would report a
//! different hash for the same contract. `.gitattributes` pins JSON under
//! `examples/` and `*.contract.json` to LF; these tests fail in a checkout
//! where it does not.
use briven_runner::{run, transport::*};
use std::{
    future::pending,
    path::{Path, PathBuf},
};

fn examples_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

fn files_under(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files_under(&path, found);
        } else {
            found.push(path);
        }
    }
}

#[test]
fn every_example_json_file_uses_lf_line_endings_only() {
    let mut files = Vec::new();
    files_under(&examples_dir(), &mut files);
    files.retain(|file| {
        file.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
    });
    assert!(
        files.len() >= 3,
        "expected the example contracts and fixtures"
    );
    for file in files {
        let bytes = std::fs::read(&file).unwrap();
        assert!(
            !bytes.contains(&b'\r'),
            "{} contains CR bytes; check .gitattributes and re-checkout",
            file.display()
        );
    }
}

/// Never called: a forbidden origin stops the run before any request.
struct NoTransport;
impl Transport for NoTransport {
    async fn send(&mut self, _: Origin, _: &Step) -> Result<Response, Failure> {
        panic!("no request may be sent")
    }
}

#[tokio::test]
async fn example_contract_hashes_match_their_lf_bytes() {
    for (name, sha256) in [
        (
            "invoice.contract.json",
            "68ca0220c728d6784b137257379e0f51bd1599325fb8374f13e7429a0ff5b156",
        ),
        (
            "payment-idempotency.contract.json",
            "d770883fa4492160e4746cf05d8f3a9ecaf2bcfb80cbb5d2ce2c5658493f9eec",
        ),
    ] {
        let bytes = std::fs::read(examples_dir().join(name)).unwrap();
        // The hash is recorded even for a forbidden origin, without any request.
        let report = run(&bytes, "http://localhost:1", &mut NoTransport, pending()).await;
        assert_eq!(report.contract_sha256.as_deref(), Some(sha256), "{name}");
    }
}
