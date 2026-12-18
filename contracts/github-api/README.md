# GitHub REST API contract pack

Four format v2 contracts that check behavior of GitHub's REST API on issues, in **a test repository that you own**. They need no GitHub-specific code in Briven: each is a fixed list of requests to `api.github.com` with assertions.

**Status: never run against GitHub.** The contracts were written on 2026-12-18 from the author's memory of GitHub's public REST API documentation. The work was done without network access, so the documentation was not opened and nothing here was checked against GitHub or against the documentation's current text. The automated tests use only Briven's GitHub-shaped mock (`briven-mock --mode github`), which was written from the same memory. A passing test therefore shows that the contracts and the mock agree with each other, not that either agrees with GitHub. [Assumptions](#assumptions-to-check-on-the-first-real-run) lists everything the pack takes for granted.

**GitHub's API has no test mode.** A run of this pack talks to GitHub's production API with a real token and creates real issues, comments and labels in the test repository. Read [What the token can reach](#what-the-token-can-reach) and [What a run leaves behind](#what-a-run-leaves-behind) before the first run.

## What each contract checks

| File | Requests | What must hold |
| --- | ---: | --- |
| `issue-roundtrip.contract.json` | 3 | Create an issue, then retrieve it by the returned number. The retrieved `number`, `id`, `node_id`, `title` and `body` equal the created ones, the title is the one that was sent, and the issue is `open`. |
| `label-idempotency.contract.json` | 6 | Create an issue without labels and add the label `briven-contract-check` to it twice. Each answer lists exactly one label, the second names the same label `id` as the first, and the issue's label list and the issue itself show it once. |
| `comment-count.contract.json` | 7 | Create an issue and write three comments. The comment list holds exactly three distinct comment IDs, and that number equals the issue's own `comments` field. |
| `issue-pagination.contract.json` | at most 12 | Create a label that only this run uses and three issues with it. Listing the issues with that label in one page returns exactly three distinct numbers. Listing them two per page, by page number until a page is empty, also returns exactly three distinct numbers: no issue twice, none missing. |

Every contract starts with `GET /user` and uses the returned `login` as the owner in every later path, so the files hold no account name. The repository name is fixed: `briven-contract-test`.

## Try it against the local mock (no token, no network)

This works in the default build. The token below is a fake that only the mock accepts.

PowerShell, from the repository root:

```powershell
cargo build --locked -p briven -p briven-mock
Start-Process -NoNewWindow .\target\debug\briven-mock.exe -ArgumentList '--mode','github','--port','8089'
$env:GITHUB_TOKEN = 'github_pat_mock_briven_local_only'
Get-ChildItem contracts\github-api\*.contract.json | ForEach-Object {
    .\target\debug\briven.exe run $_.FullName --base-url http://127.0.0.1:8089 --allow-env GITHUB_TOKEN
}
```

bash:

```bash
cargo build --locked -p briven -p briven-mock
./target/debug/briven-mock --mode github --port 8089 &
export GITHUB_TOKEN=github_pat_mock_briven_local_only
for contract in contracts/github-api/*.contract.json; do
  ./target/debug/briven run "$contract" --base-url http://127.0.0.1:8089 --allow-env GITHUB_TOKEN
done
```

`GITHUB_TOKEN` is a name that other tools use too. Setting it as above replaces, for this shell session, a token the shell already had; open a new shell afterwards if you need that token back. Do not run the mock commands with a real token in the variable: the mock accepts any value that starts like a GitHub token, so Briven would send it, to the mock on your own machine.

Stop the mock when you are done (`Stop-Process -Name briven-mock`, or `kill %1` in bash). Restart it in a fault mode to see one contract fail while the others pass:

| Mock mode | Contract that fails | What changed, with the same status and JSON shape |
| --- | --- | --- |
| `github-title-drift` | `issue-roundtrip` | Retrieval returns the title without its last character. |
| `github-label-duplicates` | `label-idempotency` | Adding a label that the issue already has puts it on the issue a second time. |
| `github-comment-count-drift` | `comment-count` | The issue's `comments` field is one less than the number of comments that are listed. |
| `github-page-gap` | `issue-pagination` | Every page after the first starts one item too late, so one issue is on no page and no issue repeats. |

`crates/cli/tests/github.rs` runs every contract against every mode and compares the whole result. The demo scripts do not run this pack.

## Run it against GitHub

### One-time setup

1. **A test repository.** Create a repository named exactly `briven-contract-test`, owned by your own user account (not by an organization), with Issues enabled. Make it private unless you want the test issues to be public. Add no issue templates, workflows or apps to it: something that labels or comments on new issues changes what the contracts count.
2. **One label.** In that repository, create a label named `briven-contract-check` (any color). The label contract adds it to an issue; creating it once means the contract does not depend on what GitHub does with a label name it has not seen.
3. **A token for that repository only.** Create a fine-grained personal access token (`github_pat_…`): resource owner your account, repository access "Only select repositories" with `briven-contract-test` alone, repository permission **Issues: Read and write** (GitHub adds Metadata: Read-only), and a short expiry. Give it no other permission.
4. **A `briven` binary built with the `https` feature.** That build compiles a C library (`aws-lc-sys`), so it needs a C compiler on `PATH`; see [the Stripe pack's notes](../stripe-test/README.md#run-it-against-stripe-test-mode) and the main README's prerequisites.

### What the token can reach

Briven sends the token to `api.github.com` and nowhere else (see below), but it cannot see or limit what the token is allowed to do there. That is decided when the token is created:

- With the fine-grained token of step 3, a mistake in a contract, or a contract someone else wrote for `api.github.com`, can read and write issues, comments and labels in the one test repository, and read public data. As GitHub's token permissions are understood, it cannot push code or reach another repository.
- A classic token (`ghp_…`) with the `repo` scope reaches every repository you can reach. Briven accepts it: it checks how a token starts, not what the token may do. Do not use one for this pack.
- In GitHub Actions, do not use the workflow's own `GITHUB_TOKEN`. It belongs to an app installation, for which `GET /user` is understood to fail, so every contract would stop at its first step. Store the fine-grained token as a repository secret under another name and map it into the variable for the step: `env: GITHUB_TOKEN: ${{ secrets.BRIVEN_GITHUB_PAT }}`.

### The run

Put the token in the environment of your own shell. Do not paste it into a contract, a command line, a chat or a file in the repository. The prompts below do not show the token as you type or paste it, and it does not enter the shell history.

PowerShell:

```powershell
cargo build --locked -p briven --features https
$env:GITHUB_TOKEN = [System.Net.NetworkCredential]::new('', (Read-Host 'GitHub token' -AsSecureString)).Password
.\target\debug\briven.exe run contracts\github-api\issue-roundtrip.contract.json --allow-host api.github.com --allow-env GITHUB_TOKEN
```

bash:

```bash
cargo build --locked -p briven --features https
read -r -s -p 'GitHub token: ' GITHUB_TOKEN && export GITHUB_TOKEN
./target/debug/briven run contracts/github-api/issue-roundtrip.contract.json --allow-host api.github.com --allow-env GITHUB_TOKEN
```

Run the other three files the same way, one at a time. Each option is given once. `briven validate <file>` shows, without reading the token, what a run would reach, read and send:

```text
valid: contract `github-issue-roundtrip` with 3 step(s)
  format: v2
  target: remote, https://api.github.com (a run needs --allow-host api.github.com)
  secret: bearer token from environment variable GITHUB_TOKEN (a run needs --allow-env GITHUB_TOKEN)
  headers: accept, user-agent, x-github-api-version
  requests: at most 3
  steps:
    user: GET /user
    create: POST /repos/{owner}/briven-contract-test/issues
    retrieve: GET /repos/{owner}/briven-contract-test/issues/{number}
```

When you are done, remove the token from the shell (`Remove-Item Env:GITHUB_TOKEN` in PowerShell, `unset GITHUB_TOKEN` in bash) and delete or let expire the token itself.

### Where Briven sends a GitHub token

- A contract whose host is `api.github.com` sends only a value that starts with `github_pat_`, `ghp_`, `gho_`, `ghu_`, `ghs_` or `ghr_`, also when it runs against a mock. Anything else is refused before a request: `credential is not a token for this host`.
- A value that starts with one of those prefixes is refused by a contract for any other host, and by a `local-demo` contract: `credential is a token for another host`. So is a longer value that holds such a token: after a character that is not a letter or a digit, for example a clone URL of the form `https://x-access-token:<token>@…`, or anywhere in the value when 20 or more letters or digits follow the prefix, for example behind a percent-encoded `%3A`. A token that is itself encoded is not recognized, and neither is a prefix with fewer than 20 letters or digits behind it that follows a letter or a digit.
- The rule for a contract's own host is applied first, so the two packs refuse each other's credentials in their own words: a contract for `api.stripe.com` refuses a GitHub token as `credential is not a test-mode key for this host`, and this pack refuses a Stripe test key as `credential is not a token for this host`.
- The token travels only in the `Authorization` header. The owner in every path comes from GitHub's answer to `GET /user`; if an answer ever repeated the token there, Briven would refuse to send the next request (`request would carry the secret outside the Authorization header`).
- Only the prefix is checked. Briven does not know whether a token is valid, whose it is, or what it may do.

### Reading the outcome

| Exit | Meaning |
| --- | --- |
| 0 | Every assertion passed. |
| 1 | GitHub answered and an assertion failed. The output names the step, operator and pointer, never the values. |
| 2 | Refused before any request: the reason and a hint are printed. |
| 3 | The run could not be completed: connection, TLS, timeout, or a list that could not be read to its end. The pages that were read were checked and nothing on them failed. |

A rejected token is **not** reported as a credential error. GitHub's answer is an ordinary response to Briven, which never prints the status code or GitHub's message, so a problem with access shows as `status_is` failing with `response status differs from the expected status` and exit 1:

- at `user`, the first step: the token is not accepted at all (GitHub is understood to answer 401), or it is of a kind that has no user;
- at the first step that creates something (`create` or `anchor`): the repository does not exist under that account or under that name, the token has no access to it (GitHub is understood to answer 404 in both cases), the Issues permission is missing (403), or issues are disabled;
- at `label` in the pagination contract, or at `label-first`: the token may not create or add labels.

Exit 3 with `request timed out` or `run deadline exceeded` means that GitHub was slower than Briven allows, which is 5 seconds for one answer and 30 seconds for a whole run. It says nothing about the API's behavior. A healthy run of the pagination contract sends 10 requests, so it needs an answer within 3 seconds on average.

Add `--format json` for the machine-readable result ([docs/result-format.md](../../docs/result-format.md)), and `--history <dir>` to keep results and see changes over time ([docs/history.md](../../docs/history.md)).

## What a run leaves behind

Format v2 can send GET and POST only, so a contract cannot close or delete what it created. Each run leaves, in the test repository:

| Contract | Created per run |
| --- | --- |
| `issue-roundtrip` | 1 open issue |
| `label-idempotency` | 1 open issue with the label `briven-contract-check` |
| `comment-count` | 1 open issue with 3 comments |
| `issue-pagination` | 4 open issues, and 1 label whose name is the node ID of the first of them |

One run of all four contracts leaves 7 open issues, 3 comments and 1 label. The titles start with `Briven contract check:`. Nothing is ever cleaned up by Briven: close the issues and delete the run labels by hand from time to time, or delete the repository and set it up again. How GitHub limits the number of issues or labels in a repository was not looked up.

Anyone who watches the repository is notified of each new issue and comment, as for any other.

## Assumptions to check on the first real run

Each of these is how the author remembers GitHub's documentation, which was not opened for this pack. Each could make a healthy API fail a contract if it is wrong, or wrong for your account.

Requests and access:

1. `GET /user` answers **200** with the `login` of the account a personal access token belongs to, for a fine-grained token that has no account permission.
2. A request needs a `User-Agent` header. Briven sends none by itself, so every step names one: `briven-contract-check`.
3. `Accept: application/vnd.github+json` and `X-GitHub-Api-Version: 2022-11-28` are accepted, and GitHub still serves that API version. A version it has retired is understood to be answered with 400.
4. The token is accepted as `Authorization: Bearer <token>`.
5. A fine-grained token with **Issues: Read and write** on the repository may create issues and comments, create a label in the repository, and put labels on issues.

Issues:

6. `POST /repos/{owner}/{repo}/issues` with `title` and `body` answers **201** with the issue, which has `number`, `id`, `node_id`, `title`, `body`, `state: "open"`, `comments: 0` and an empty `labels` array.
7. `GET /repos/{owner}/{repo}/issues/{number}` answers **200** with the same `number`, `id`, `node_id`, `title` and `body`. The title and body the pack sends have no leading or trailing spaces and no line breaks, so GitHub is assumed to store and return them unchanged.

Labels:

8. `POST …/issues/{number}/labels` with `{"labels": ["<name>"]}` answers **200** with a bare JSON array of all labels the issue then has, each with `id` and `name`. Adding a label that the issue already has is not an error and changes nothing. This is the behavior the label contract exists to check.
9. `GET …/issues/{number}/labels` answers 200 with the same bare array, and the issue itself lists the same labels under `labels`.
10. `POST /repos/{owner}/{repo}/labels` with `name`, `color` (six hexadecimal digits without `#`) and `description` answers **201** with the label, whose `name` is the name that was sent.
11. An issue's `node_id` is acceptable as a label name: it is assumed to be at most 50 characters of letters, digits, `_` and `-`. Label names are understood to be unique without regard to letter case, so two node IDs that differ only in letter case would collide, and the second run would fail at `label`. That is not expected to happen in practice.
12. `POST …/issues` with `"labels": ["<name>"]` puts an existing label on the new issue when the token may label issues. GitHub is understood to drop the labels silently otherwise, so each of the three issues asserts that it has exactly that one label.

Comments:

13. `POST …/issues/{number}/comments` with `{"body": "…"}` answers **201** with the comment, which has `id` and the `body` that was sent.
14. `GET …/issues/{number}/comments?per_page=100` answers 200 with a bare array of the issue's comments, and the issue's `comments` field is their number. Both already show the third comment when they are read right after it was written.

Lists and pages:

15. `GET /repos/{owner}/{repo}/issues?labels=<name>&state=all` lists exactly the issues that have that label, as a bare JSON array of at most `per_page` items. `per_page` may be 2 or 100, `page` counts from 1, and a page past the end of the list is an empty array with status 200.
16. The order of that list is the same for every page request, so pages of two neither repeat nor skip one of three issues that were created within a second or two of each other.
17. What is read reflects what was written just before. That holds for a single object as for a list or a count: an issue can be retrieved, labeled and commented on right after the request that created it was answered. If GitHub answers a request from a copy that lags behind writes, a healthy API fails a contract. An object that is not there yet shows as `status_is` failing at `retrieve`, `label-first`, `comment-a` or `issue`. A list or a count that lags shows as a count that differs in the comment and pagination contracts.

Limits:

18. A run of all four contracts sends at most 28 requests, 13 of which create something, at least 250 ms apart. GitHub's guidance on secondary rate limits is remembered as asking for more time between requests that create content. Thirteen such requests are not expected to reach a limit, but if they do GitHub answers 403 or 429, which shows as a `status_is` failure. Leave a minute or more between runs of the pack, and do not run it in a loop.
19. Nothing else changes issues in the repository while a contract runs.
20. GitHub answers within Briven's time limits, which the pack cannot change: 5 seconds for one answer and 30 seconds for a run. The pagination contract sends 10 requests when the list is healthy and at most 12. How long GitHub takes to create an issue was not measured.

## Limits to know

- **This is not a test mode.** A passing run says that these checks held for one repository at one moment on GitHub's production API. Briven's other remote pack, for Stripe, runs in a test mode; GitHub's REST API has none.
- **The owner is the token's own account.** A repository owned by an organization, or one with another name, needs edited copies of the contracts with the owner or the name written into each path.
- **GitHub.com only.** The token rules are for `api.github.com`. A contract for a GitHub Enterprise Server host is a contract for another host, which Briven does not send a GitHub token to.
- **A redirect is not followed.** If the account or the repository was renamed and GitHub answers with a redirect, the step fails `status_is`.
- **The comment contract counts, it does not compare text.** It checks that three distinct comments are listed and that the issue's count agrees. Each comment's body is checked when it is created, not when it is listed.
- **Sequential only.** The pack does not test concurrent writes. Runs do not share state, since each makes its own issues, but two runs at the same moment double the request rate.
- **`has_more` is not used.** GitHub's lists are understood to say whether more pages exist in the `Link` response header, which format v2 cannot read. The pagination contract asks for the next page number until a page is empty, at most 5 pages.
- At most 12 requests per contract, at least 250 ms apart, so each contract takes a few seconds against GitHub.

## Where the mock is not GitHub

The mock exists to show each contract passing and failing. It is not evidence about GitHub: it was written from the same memory as the contracts, and the GitHub side of this list was not checked against GitHub.

Looser than GitHub, so the mock could hide a mistake in a contract you write yourself:

- It accepts any value that starts like a GitHub token. It knows no permissions and no rate limits, and never answers 429 or a server error. Its only 403 is for a request without a `User-Agent` header.
- It does not look at the `Accept` header.
- Its IDs and node IDs are sequential made-up values, its times are made up, and a list always shows what was just written.
- Every issue stays open, so `state=closed` lists nothing.

Stricter than GitHub, so it hides nothing:

- A query parameter or a body field it does not implement is answered with 422 instead of being ignored. Of the list parameters it knows `labels`, `state`, `sort=created`, `direction`, `per_page` and `page`.
- It takes the token only as `Authorization: Bearer`, and only the API version `2022-11-28`.
- A number in a path or a query must be written in plain decimal digits. `per_page` is 1 to 100: a larger number is answered with 422, where GitHub is understood to return at most 100 items.
- A request body may be at most 64 KiB. A longer one is answered with 413 in plain text.
- There is one user, `briven-mock`, and one repository. It keeps at most 512 issues, 512 labels and 512 comments, and then asks to be restarted.

None of this affects the four contracts as written.
