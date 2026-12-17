# Security policy

## Reporting a vulnerability

Report vulnerabilities privately through GitHub's private vulnerability reporting: open the repository's **Security** tab and choose **Report a vulnerability**, or go to <https://github.com/briven-hq/briven/security/advisories/new>.

Do not open a public issue, pull request or discussion for a suspected vulnerability.

Please include:

- the affected commit or version,
- the steps to reproduce, ideally a minimal contract file and the exact command,
- what an attacker could achieve, and
- a suggested fix, if you have one.

Use fake data only. Do not include real credentials, tokens or customer data in a report.

## What to expect

Briven is a small, early-stage project, so responses are best effort. The report stays private in the advisory, where we will acknowledge it, discuss a fix and agree on disclosure with you. We credit reporters in the published advisory unless they prefer otherwise.

## Supported versions

Briven is a 0.1 developer preview with no published releases. Only the latest commit on `main` receives fixes.

## Scope

In scope: the `briven` command and its libraries (`briven-contract`, `briven-runner`), for example:

- a request that leaves loopback or reaches an origin the runner should reject,
- reading a file that the contract path guards should reject,
- response data, contract contents or file paths appearing in results or diagnostics, beyond what [docs/result-format.md](docs/result-format.md) documents,
- a crash, hang or unbounded memory or time use caused by a crafted contract or response.

`briven-mock` is a local demonstration fixture, not a service to deploy. Report it privately only if it can be made to listen beyond loopback or to affect the host; other mock behavior can go in a normal issue. Report vulnerabilities in dependencies to their maintainers, and tell us as well if Briven is affected.
