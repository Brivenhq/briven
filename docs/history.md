# Run history and drift detection

`briven run … --history <dir>` keeps the result of each run in a local folder. `briven history <dir>` reads that folder and reports, per contract, when the observed behavior changed: a contract or a step that passed before and fails now, or the reverse, with the start times of both runs.

Added in v0.3 ([ADR 0011](decisions/0011-adoption.md)). SPEC section 5 is authoritative where this document and it differ.

## Example from an actual run

Two runs of the example contract on the Windows verification machine, the first against the mock in `healthy` mode and the second against it in `regression` mode. Start the mock as in the README quickstart, then:

```powershell
briven run examples/invoice.contract.json --history .briven-history; $LASTEXITCODE   # 0
# restart the mock with --mode regression
briven run examples/invoice.contract.json --history .briven-history; $LASTEXITCODE   # 1
briven history .briven-history; $LASTEXITCODE                                         # 0
```

```text
history: 2 result(s) read

invoice-roundtrip (local-demo): 2 run(s)
  now: assertion_failed since 2026-12-18T14:04:23.0151622Z (1 judged run(s))
    failing step retrieve:
      assertion 2 (json_equals_capture): value differs from the expected value
  changed at 2026-12-18T14:04:23.0151622Z: passed -> assertion_failed (previous judged run 2026-12-18T14:04:22.9878213Z)
    step retrieve: passed -> assertion_failed
      assertion 2 (json_equals_capture): passed -> failed (value differs from the expected value)
  runs, newest first:
    2026-12-18T14:04:23.0151622Z  assertion_failed
    2026-12-18T14:04:22.9878213Z  passed
```

The run output itself is unchanged by `--history`. The folder then held two files:

```text
20261218T140422.987821300Z-7052ea89-89fb-408a-8fe5-92ffd1120737.json
20261218T140423.015162200Z-41fbeb50-d7f3-43b8-9ed5-7aff4296acb2.json
```

## What is saved

One file per run. It holds exactly the document that `--format json` prints for that run, byte for byte, whichever format the run printed. [result-format.md](result-format.md) describes that document field by field.

So a history folder holds nothing a result could not already hold:

- **Saved:** the contract `id`, step `id`s and assertion pointers (all written by the contract's author); the SHA-256 of the file that was named on the command line; the confirmed host of a remote run; the run id, the start time and the durations; the number of pages a paginated step received; the result format's version, the runner's version and the environment label; and operators, statuses, outcomes and fixed reasons.
- **Never saved:** response or request bodies, headers and status codes; actual or expected values; the credential, in whole or in part, or the name of the variable it came from; the base URL; the contract's path; the history folder's path.

Nothing is filtered out to achieve this. A result has no field that holds response data, request data or anything from the environment, and the history file is that result.

Three of its fields depend on what happened without holding it. Durations and the page count of a paginated step are numbers that the API's behavior decides. The SHA-256 is computed over the file that was named, also when that file is not a contract. A digest does not show a file's content, but the content of a short or guessable file can be found by trying candidates against the digest. Do not pass Briven a file that holds a secret.

Every result is saved, including a run that was refused (`invalid`) and one that could not be completed (`execution_error`). A usage error has no result document, so it saves nothing.

### File names

`<date>T<time>.<nanoseconds>Z-<run id>.json`, for example `20261218T140422.987821300Z-7052ea89-89fb-408a-8fe5-92ffd1120737.json`. Both parts are the result's own `started_at` and `run_id`, which the runner generates. Nothing from a contract, a response or the command line becomes part of a file name, so a contract cannot steer a file to another place or another name. Names sort by start time, and the run id makes each name unique.

### How a file is written

1. Before the contract is read and before anything is sent, the folder is made ready. It is created if it is missing, parents included. Then an empty file is created in it and removed again (`.check-<process id>-<time>.tmp`), to see that the folder takes files. If any of this fails, or the path names something that is not a folder, the command ends with exit 2 and `error: the history directory could not be created, is not a directory or cannot be written to; nothing was run`. So a run is not started when its result could not be kept at that moment.
2. After the run, the document is written to a temporary file in the same folder (`.<name>.tmp`), flushed to disk and renamed to its final name. The temporary file is created new, so a temporary file that is already there is never written over. A report ignores temporary files, so it never reads part of a result, whatever is running at the same time. A run that is stopped between writing and renaming leaves its temporary file in the folder; such a file can be deleted.
3. If the file cannot be saved after the run, the result is still printed and stderr says `error: the result could not be saved to the history directory`. This happens when the folder stopped taking files after the check in step 1, for example because it was removed or the disk filled up. A run that would have exited 0 exits 3 instead: a pass that was not recorded is not reported as a success. Any other run keeps its own exit code, so a regression is still exit 1.

A path written as a network, device or verbatim path (`\\server\share`, `//server/share`, `\\?\C:\…`, `\\.\…`) is refused as a history folder before the file system is touched, as it is for a contract path. On Windows that includes a path with a reserved device name such as `NUL`, `CON` or `COM1` in it. The check reads the path as text. A local path that leads to a network drive, such as a mapped drive letter or a mount point, is not recognized as one. A folder whose name starts with `--` must be written with a prefix such as `./--name`; an argument that starts with `--` where the folder belongs is a usage error.

### Many runs at once

Any number of runs may save into one folder at the same time. Each writes its own file under its own unique name, and no run reads or changes another's file. The test suite starts 16 runs at once while a reader keeps reporting, and checks that there are exactly 16 complete files, no temporary file left and no file skipped by the reader. A second test looks at the folder while one file is being written, and checks that only the temporary file exists then and that a report reads nothing of it.

## What the report shows

`briven history <dir> [--format text|json|markdown]` only reads. It runs nothing, sends nothing, reads no environment variable and writes no file.

- **Timelines.** Results are grouped by contract `id` and by where the run was made: `local-demo`, or `remote` with its host. A contract run against a local mock and against the real API therefore has two timelines, which are never compared with each other. Within a timeline, runs are ordered by start time.
- **Judged runs.** A run is *judged* when the API answered and the answers were checked: `passed` or `assertion_failed`. A run that ended as `execution_error` says nothing about the API's behavior, so it is listed but never compared, and it does not interrupt a series: pass, connection failure, pass is not a change.
- **Changes.** Each judged run is compared with the judged run before it. A change is reported when the run status differs, or when a step's status or an assertion's outcome or reason differs while the run status stays the same (for example a contract that keeps failing, but now at an earlier step). A step that fails in both runs is also reported when the two results do not list the same checks for it, because it may then fail in another way.
- **Steps and assertions.** For each change the report names the steps that differ. A step that was skipped or absent in the earlier run and fails now is shown as `not evaluated -> assertion_failed`. Assertions are identified by their position in the step's list of checks in the result, counted from 1, and their operator. That is the assertion's position in the contract, with one exception that is described under [Limits and cautions](#limits-and-cautions). They are compared one by one only when both runs list the same checks for the step: the same operators at the same pointers, in the same order. Otherwise the step is reported with the note that its assertions were not compared, unless it passed in both runs.
- **Changed contract.** When the two runs of a change were made with different contract bytes (`contract_sha256` differs), the report says so: `the contract file differs between these runs`. The change may then come from the contract and not from the API. A contract file that changed is mentioned only as part of a change: when the runs before and after show the same behavior, the series continues without a note. The JSON report gives the `contract_sha256` of every run.
- **Now.** `now: <status> since <time> (<n> judged run(s))` gives the latest judged status, the start of the first run of the unbroken series with that status, and how many judged runs that series has. If the latest run was not judged, a second line says so.
- **Failing now.** When the latest judged run failed, the report names each step that failed in it and each failed assertion of that step, with its fixed reason: `failing step retrieve:` and `assertion 2 (json_equals_capture): value differs from the expected value`. A contract that has failed in every run has no change to report, and this is where it shows what fails. The run's own status decides: a file that says its run passed lists nothing here, whatever its steps say.
- **Not run.** Results without a contract id come last, under `not run`: runs that were refused before they started (`invalid`), and a run that could not start at all (`execution_error` with `runtime unavailable`). If exactly one contract in the folder has the same file hash, the line names it (`same file as contract <id>`).

The text report lists at most 20 changes and 20 runs per contract, and 20 results under `not run`, newest first, and says how many earlier ones it left out. The Markdown report cuts its lists the same way. The JSON report holds all of them.

### What a report repeats from a file

A history folder is an ordinary folder, and a report treats its files as untrusted input. A file is opened only if its name has the form that saving gives a result (see [File names](#file-names)). It is used only if it is a complete result document and its name is the name of the result it holds. A complete result document is valid JSON of at most 1 MiB with `schema_version` 1 and every field a report uses in the form the result format gives it. Every other `.json` file is counted as skipped and never quoted.

Of a file that is used, a report repeats only:

- the contract `id` and step `id`s, which must be slugs (`a-z`, `0-9`, `_`, `-`, at most 64 characters, starting with a letter) that hold no key marker (see below),
- the host, which must be a lowercase DNS name,
- timestamps, run ids and SHA-256 digests in their exact formats,
- and the fixed words of the result format: statuses, outcomes, operators and reasons.

A reason that is not one of the fixed reasons is shown as `unrecognized reason`, and an operator that is not one of the five operators as `unrecognized`. The text and Markdown reports use the same words for a failed assertion that has no reason at all; the JSON report gives `null` for it. Pointers are never shown; a report uses them only to tell the checks of a step apart.

An id is not repeated if it holds one of the key markers that contract format v2 refuses in a contract: `sk_live_`, `sk_test_`, `rk_live_`, `rk_test_`, `whsec_` or `github_pat_`, or `ghp_`, `gho_`, `ghu_`, `ghs_` or `ghr_` followed by 20 or more letters or digits (since v0.3 part 4). The file is skipped. A format v2 contract cannot have such an id. A format v1 contract can, since v1 contracts are not checked for key markers: its runs are saved, and a report skips them.

So text from an edited file reaches a report only where it has one of these forms: a slug where an id belongs, a DNS name where the host belongs, and so on. Control characters, terminal escape sequences and free text cannot be brought into a report or a CI log this way. A made-up contract id or host of an allowed form can: whoever can write to the folder decides what a report shows (see [Limits and cautions](#limits-and-cautions)).

### Files a report does not use

| File | Treatment |
| --- | --- |
| A name that does not end in `.json`, or starts with `.` | Ignored, not counted. This includes temporary files of runs in progress. |
| Another `.json` name than the one saving gives a result | Skipped and counted, never opened. A result that was copied, or saved by other means under a name of your own, is not part of the history. |
| A symbolic link, a folder or anything else that is not an ordinary file | Skipped and counted. A symbolic link is not followed. A hard link is an ordinary file and is read. |
| Larger than 1 MiB | Skipped and counted, without being read. |
| Not a complete result: cut short, empty, not JSON, another `schema_version`, a field missing or malformed, a contract or step id that holds a key marker | Skipped and counted. |
| A name that is not the name of the result inside: another start time or another run id | Skipped and counted. |
| A second result with a `run_id` that was already read | Skipped and counted. The result with the earlier time in its name is the one that counts. |
| More than 10,000 files with a result's name | The 10,000 with the newest time in their names are read. The rest are counted as `older file(s) not read`. |

The first line of the text report says how many results were read, how many files were skipped and how many were not read. The JSON report has the same three numbers.

Whether a file is an ordinary file is checked by its name before it is opened, and again on the opened file. Another program could swap the file for a link between the two checks. What is read is then still an ordinary file of at most 1 MiB, and it is used only if it is a result whose own start time and run id give the file's name.

## Markdown report

`--format markdown` prints the report as Markdown, for a place that renders it, such as the summary of a GitHub Actions job. The [GitHub Action](../action/README.md) adds it to the job summary. For the two runs of the example above:

```markdown
#### Run history

2 result(s) read.

| Contract | Environment | Runs | Latest run | Behavior now | Since |
| --- | --- | --- | --- | --- | --- |
| `invoice-roundtrip` | `local-demo` | 2 | `assertion_failed` | `assertion_failed` | `2026-12-18T14:04:23.0151622Z` |

Failing now:

- `invoice-roundtrip` (`local-demo`), step `retrieve`, assertion 2 (`json_equals_capture`): value differs from the expected value

Behavior changes between judged runs, newest first:

- `invoice-roundtrip` (`local-demo`) at `2026-12-18T14:04:23.0151622Z`: `passed` -> `assertion_failed` (previous judged run `2026-12-18T14:04:22.9878213Z`)
  - step `retrieve`: `passed` -> `assertion_failed`
    - assertion 2 (`json_equals_capture`): passed -> failed (value differs from the expected value)
```

- **The table** has one row per timeline: the contract id, the environment (with the host of a remote run), the number of runs, the status of the latest run (with its fixed reason if it was not judged), the latest judged status, and since when. A timeline without a judged run says `no judged run`. The table is not cut.
- **Failing now** lists every failed assertion of the latest judged run of each timeline, with its fixed reason. A failed step that lists no assertion has a line of its own. Beyond 20 lines the list says how many more steps or assertions fail.
- **Behavior changes** lists the changes of all timelines together, newest first, each with its steps and assertions as in the text report. When there are timelines and no change, one sentence says so.
- **Results without a contract id** lists the refused runs, newest first.
- Each of the three lists shows at most 20 entries and then says how many it left out.

The Markdown report repeats from a file what the text report repeats, and nothing in a file can add markup to it. Ids, host names, timestamps, statuses and operators are put in code spans and only if they consist of letters, digits and `_`, `.`, `:`, `-`; anything else is shown as `unrecognized`. Everything else is fixed text of this program. Run ids and digests are not shown. Like the text report, the Markdown report is for people and may change in any release.

## JSON report

`--format json` prints one JSON document and a newline. It is ASCII. `history_version` is `1`.

```json
{"contracts":[{"changes":[{"at":"2026-12-18T14:04:23.0151622Z","contract_changed":false,"from":"passed","previous_at":"2026-12-18T14:04:22.9878213Z","previous_run_id":"7052ea89-89fb-408a-8fe5-92ffd1120737","run_id":"41fbeb50-d7f3-43b8-9ed5-7aff4296acb2","steps":[{"assertions":[{"from":"passed","index":2,"operator":"json_equals_capture","previous_reason":null,"reason":"value differs from the expected value","to":"failed"}],"assertions_compared":true,"from":"passed","id":"retrieve","to":"assertion_failed"}],"to":"assertion_failed"}],"contract_id":"invoice-roundtrip","current":{"failing":[{"assertions":[{"index":2,"operator":"json_equals_capture","reason":"value differs from the expected value"}],"id":"retrieve"}],"runs":1,"since":"2026-12-18T14:04:23.0151622Z","status":"assertion_failed"},"environment":"local-demo","runs":[{"contract_sha256":"68ca0220c728d6784b137257379e0f51bd1599325fb8374f13e7429a0ff5b156","reason":null,"run_id":"7052ea89-89fb-408a-8fe5-92ffd1120737","started_at":"2026-12-18T14:04:22.9878213Z","status":"passed"},{"contract_sha256":"68ca0220c728d6784b137257379e0f51bd1599325fb8374f13e7429a0ff5b156","reason":null,"run_id":"41fbeb50-d7f3-43b8-9ed5-7aff4296acb2","started_at":"2026-12-18T14:04:23.0151622Z","status":"assertion_failed"}]}],"files_not_read":0,"files_skipped":0,"history_version":1,"not_run":[],"results_read":2}
```

| Field | Type | Meaning |
| --- | --- | --- |
| `history_version` | integer | Always `1` for this format. |
| `results_read` | integer | Complete results that were read. |
| `files_skipped` | integer | `.json` files that were not used; see the table above. |
| `files_not_read` | integer | Files with a result's name beyond the 10,000 newest. |
| `contracts` | array | One timeline per contract and environment, ordered by contract id, then environment, then host. |
| `not_run` | array | Results without a contract id, oldest first. |

A timeline:

| Field | Type | Meaning |
| --- | --- | --- |
| `contract_id` | string | The contract's `id`. |
| `environment` | string | `local-demo` or `remote`. |
| `host` | string, optional | The confirmed host. Present only when `environment` is `remote`. |
| `current` | object or `null` | `status` (`passed` or `assertion_failed`), `since` (start time of the first run of the series), `runs` (judged runs in the series) and `failing`. `null` when the timeline has no judged run. |
| `current.failing` | array | The steps that failed in the latest judged run: `id` and `assertions`, each with `index`, `operator` and `reason` (a fixed reason, `unrecognized reason` or `null`). Empty when that run passed. |
| `changes` | array | Differences between consecutive judged runs, oldest first. |
| `runs` | array | Every run of the timeline, oldest first: `run_id`, `started_at`, `status`, `reason` (a fixed reason, `unrecognized reason` or `null`) and `contract_sha256`. |

A change:

| Field | Type | Meaning |
| --- | --- | --- |
| `at`, `run_id` | string | Start time and id of the later run. |
| `previous_at`, `previous_run_id` | string | Start time and id of the judged run before it. |
| `from`, `to` | string | The two run statuses, each `passed` or `assertion_failed`. They are equal when only steps or assertions differ. |
| `contract_changed` | boolean | Whether `contract_sha256` differs between the two runs. |
| `steps` | array | The steps that differ: `id`, `from` (`passed`, `assertion_failed` or `not evaluated`), `to`, `assertions_compared` and `assertions`. `from` and `to` are equal when only assertions differ, or when the step fails in both runs and its checks could not be compared. The array is empty when only the run status differs, for example because the step that failed is no longer part of the contract. |

An entry of `assertions`: `index` (position in the step's list of checks in the result, from 1), `operator`, `from` (`passed`, `failed` or `not evaluated`), `to` (`passed` or `failed`), `reason` and `previous_reason` (a fixed reason, `unrecognized reason` or `null`). When `assertions_compared` is `false`, the two runs did not list the same checks for the step, and `assertions` holds only the checks that fail now, if the step was not evaluated before, or nothing.

An entry of `not_run` has the fields of a run and `contract_id`: the one contract in the folder with the same file hash, or `null`.

Key order is not part of the format. New fields may be added within `history_version` 1; a consumer should ignore fields it does not know. The text and Markdown reports are for people and may change in any release.

## Exit codes

| Exit | When |
| --- | --- |
| 0 | A report was printed, whatever it shows. |
| 2 | Usage error, or the folder could not be read: `error: the history directory could not be read`. A missing folder is not created. |
| 3 | The report could not be written to stdout, for example because the program reading it closed the pipe. A stdout that was already closed when the command started is not noticed: nothing is printed and the exit code is 0. The same is true of `briven run`, which then exits with the code of its result. |

`briven history` does not turn a change into a failing exit code. `briven run` already exits 1 when the contract fails, and that is the code to gate a CI job on; the report explains what changed and since when.

## Limits and cautions

- **Not tamper-evident.** Anyone who can write to the folder can add, change or remove results, and the report will say what the files say. Nothing is signed. A made-up result with a start time in the future is the newest run of its contract for every report until that time has passed. Treat a history folder like any other build output.
- **Local only.** There is no upload, no shared store and no locking between machines. Paths written as network paths are refused; a mapped drive or a mount point is not recognized as one.
- **No pruning.** Briven never deletes a history file, and it does not remove the temporary file of a run that was stopped while saving. Remove old files yourself; the 10,000-file limit only bounds what one report reads.
- **Large folders.** A report is built in memory and printed whole. Results that Briven wrote are small: 10,000 of them make a report of a few megabytes. A folder filled with made-up results of the largest size a report accepts is different. In the review of this feature, 10,000 such files (223 MiB) made a JSON report of 417 MB that needed 4.5 GiB of memory. The command is then slow, or the system stops it. Nothing else happens.
- **Time comes from the machine that ran the contract.** Runs are ordered by their `started_at`. Runs saved from machines whose clocks disagree may be ordered wrongly.
- **Two runs are compared, not a trend.** A change is a difference between one judged run and the judged run before it. There is no flakiness detection and no statistics.
- **A paginated list that was not read to its end** reports only its failed checks ([result-format.md](result-format.md#unfinished-lists)), so its assertions cannot be compared one by one with a complete run. The report says so for that step. For such a step, `assertion N` counts the checks that the result lists, so N can be smaller than the assertion's position in the contract. The operator is always the right one.
- **Contract ids identify contracts.** Two different contracts with the same `id` share a timeline. When a change is reported between two runs that were made with different contract bytes, the report says so. When the two runs show the same behavior, it says nothing: a contract that was edited and still passes continues the series it had.
- **Ids, pointers and the host are stored and ids and the host are shown.** They are written by the contract's author. Do not put sensitive information in them.
- **Disk durability.** A file is flushed before it is renamed, but the folder entry itself is not flushed, so a power loss right after a run may still lose that run's file. It cannot leave a partial file under a result's name.
