# Security policy

## Reporting a vulnerability

Report vulnerabilities privately through GitHub's private vulnerability reporting: open the repository's **Security** tab and choose **Report a vulnerability**, or go to <https://github.com/brivenhq/briven/security/advisories/new>.

Do not open a public issue, pull request or discussion for a suspected vulnerability.

Please include:

- the affected commit or version,
- the steps to reproduce, ideally a minimal contract file and the exact command,
- what an attacker could achieve, and
- a suggested fix, if you have one.

Use fake data only. Do not include real credentials, tokens or customer data in a report. A test-mode key is still a credential: replace it with a made-up value of the same shape.

## What to expect

Briven is a small, early-stage project, so responses are best effort. The report stays private in the advisory, where we will acknowledge it, discuss a fix and agree on disclosure with you. We credit reporters in the published advisory unless they prefer otherwise.

## Supported versions

Briven is a 0.1 developer preview with no published releases. Only the latest commit on `main` receives fixes.

## Scope

In scope: the `briven` command and its libraries (`briven-contract`, `briven-runner`), for example:

- a request that leaves loopback or reaches an origin the runner should reject,
- a remote request to a host that `--allow-host` did not confirm, a redirect that is followed, a request through a proxy, or a TLS connection made without certificate verification,
- a credential, or any part or encoding of one, appearing in any output; a credential sent anywhere other than the `Authorization` header to the confirmed host or mock, in a form the documented check recognizes (as it is, percent-encoded or JSON-escaped); or an environment variable read without `--allow-env` naming it,
- a live or production credential that Briven documents as refused and sends anyway, or a Stripe test key sent by a contract that does not declare `api.stripe.com`,
- reading a file that the contract path guards should reject,
- response data, contract contents or file paths appearing in results or diagnostics, beyond what [docs/result-format.md](docs/result-format.md) documents,
- a crash or hang, or memory or time use beyond the documented bounds, caused by a crafted contract or response. The bounds are in [docs/SPEC.md](docs/SPEC.md) section 4A: 256 KiB per response, 20 pages per step, 50 requests and 30 seconds per run. Within them an API under test can make a run use several hundred megabytes of memory; that is a known limit, not a vulnerability.

Known limits that are documented, and so are not vulnerabilities by themselves, are listed under Limitations in the [README](README.md): for example, a live key from a provider that does not mark its keys is not recognized, and a key that an API returns in a transformed form is not recognized by the check on outgoing requests.

`briven-mock` is a local demonstration fixture, not a service to deploy. Report it privately only if it can be made to listen beyond loopback, to affect the host, or to return or print the `Authorization` value it was sent; other mock behavior can go in a normal issue. Report vulnerabilities in dependencies to their maintainers, and tell us as well if Briven is affected.
