#!/usr/bin/env bash
# Runs Briven contracts inside a GitHub Actions job: the script behind
# action.yml. README.md in this folder describes the inputs.
#
# Inputs arrive as environment variables that action.yml sets. Nothing a
# workflow passes is pasted into shell text, so no input can run as code. Of
# its inputs the script shows two: the path of each contract, when it consists
# of plain path characters, and the history folder, which it writes to the
# step's outputs. It prints no other input and no environment variable; bash
# itself names the briven binary if that file cannot be started. The job
# summary is built from exit codes, fixed words and the output of
# `briven history --format markdown`, which holds no values.
#
# The secret, if there is one, stays in the environment variable the workflow
# put it in. Only the variable's NAME is handled here. `briven run` is started
# with the variable set. Every other program is started from a copy of this
# shell that has dropped the variable first. That keeps the secret out of the
# build and the report by default. It does not isolate them: a program in the
# same job can find other ways to read it.
#
# Exit code: 0 when every contract exited 0, 1 when at least one did not,
# 2 when the inputs are unusable or Briven could not be built. With exit code
# 2 no contract was run.
#
# Written for bash 3.2 and later, which is what macOS runners have.
set -euo pipefail
export LC_ALL=C

stop() {
  printf 'error: %s\n' "$1" >&2
  exit 2
}

# Whether a value is on one line. A path with a line break in it could add
# lines of its own to the files GitHub reads back.
one_line() {
  case "$1" in
    *$'\n'* | *$'\r'*) return 1 ;;
  esac
}

contracts_input="${BRIVEN_CONTRACTS:-}"
base_url="${BRIVEN_BASE_URL:-}"
allow_host="${BRIVEN_ALLOW_HOST:-}"
allow_env="${BRIVEN_ALLOW_ENV:-}"
https="${BRIVEN_HTTPS:-false}"
history="${BRIVEN_HISTORY_DIR:-}"
bin="${BRIVEN_BIN:-}"
temp="${RUNNER_TEMP:-}"

if [ -z "$temp" ] || ! [ -d "$temp" ] || ! one_line "$temp"; then
  stop 'RUNNER_TEMP does not name a folder; this script is meant to run in a GitHub Actions job'
fi
# The build is started in another folder, so the path must not depend on the
# folder it is read in.
case "$temp" in
  /* | [A-Za-z]:[\\/]*) ;;
  *) stop 'RUNNER_TEMP does not name a folder; this script is meant to run in a GitHub Actions job' ;;
esac
for value in "$base_url" "$allow_host" "$history" "$bin"; do
  one_line "$value" || stop 'an input other than "contracts" spans more than one line'
done
case "$https" in
  true | false) ;;
  *) stop 'the input "https" must be "true" or "false"' ;;
esac
# A NAME, never a value: an uppercase letter, then up to 63 uppercase letters,
# digits or underscores, which is what `briven run --allow-env` accepts. The
# check is made here as well, so that a secret put in this input by mistake
# reaches no command line and no message. It looks at the form only: a secret
# that happens to have the form of a name passes it.
case "$allow_env" in
  *[!A-Z0-9_]* | [!A-Z]*)
    stop 'the input "allow-env" must be the NAME of an environment variable, not its value'
    ;;
esac
if [ "${#allow_env}" -gt 64 ]; then
  stop 'the input "allow-env" must be the NAME of an environment variable, not its value'
fi
if [ -n "$allow_host" ] && [ "$https" != true ] && [ -z "$bin" ]; then
  stop 'the input "allow-host" needs "https" set to "true"'
fi
if [ -z "$history" ]; then
  history="$temp/briven-history"
fi

# One contract per line. A line that names a folder stands for the
# *.contract.json files directly inside it, in name order.
contracts=()
while IFS= read -r line || [ -n "$line" ]; do
  # Spaces, tabs and the carriage return of a Windows line ending.
  line="${line#"${line%%[![:space:]]*}"}"
  line="${line%"${line##*[![:space:]]}"}"
  if [ -z "$line" ]; then
    continue
  fi
  # A name that starts with a dash is a path, not an option.
  case "$line" in
    -*) line="./$line" ;;
  esac
  if [ -d "$line" ]; then
    # `pack/` and `pack` name the same folder.
    while [ "${line%/}" != "$line" ]; do
      line="${line%/}"
    done
    found=0
    for file in "$line"/*.contract.json; do
      if [ -f "$file" ]; then
        contracts+=("$file")
        found=1
      fi
    done
    if [ "$found" -eq 0 ]; then
      stop 'a folder named in "contracts" holds no *.contract.json file'
    fi
  else
    contracts+=("$line")
  fi
done <<<"$contracts_input"

total="${#contracts[@]}"
if [ "$total" -eq 0 ]; then
  stop 'the input "contracts" names no contract file'
fi
if [ "$total" -gt 50 ]; then
  stop 'the input "contracts" names more than 50 contract files'
fi

# Runs a command without the secret in its environment: a copy of this shell
# drops the variable and then becomes the command. No other program is started
# to do this, so none is started with the variable.
without_secret() {
  (
    if [ -n "$allow_env" ]; then
      unset "$allow_env"
    fi
    exec "$@"
  )
}

# Runs rustup for the build. Besides the secret, the command is given none of
# the variables through which a job's environment changes what rustup and
# cargo download, what they run in place of the compiler, or where the build's
# output goes. CARGO_HOME and RUSTUP_HOME stay: they say where Rust is.
build_tool() {
  (
    if [ -n "$allow_env" ]; then
      unset "$allow_env"
    fi
    # Windows does not tell the names of variables apart by letter case.
    shopt -s nocasematch
    while IFS= read -r name; do
      case "$name" in
        CARGO_HOME | RUSTUP_HOME) ;;
        CARGO_* | RUSTUP_* | RUSTC | RUSTC_* | RUSTDOC | RUSTFLAGS | RUSTDOCFLAGS)
          unset "$name"
          ;;
      esac
    done <<<"$(compgen -e)"
    shopt -u nocasematch
    exec "$@"
  )
}

# Whether rustup already has the toolchain, so that nothing is downloaded when
# it is there.
has_toolchain() {
  local line
  while IFS= read -r line; do
    line="${line%$'\r'}"
    case "$line" in
      "$1" | "$1"-* | "$1 "*) return 0 ;;
    esac
  done <<<"$(build_tool rustup toolchain list 2>/dev/null || true)"
  return 1
}

# The release that rust-toolchain.toml pins: the value of its `channel` line.
pinned_channel() {
  local line key value
  while IFS= read -r line || [ -n "$line" ]; do
    line="${line%$'\r'}"
    line="${line%"${line##*[![:space:]]}"}"
    key="${line%%=*}"
    key="${key%"${key##*[![:space:]]}"}"
    if [ "$key" != channel ]; then
      continue
    fi
    case "$line" in
      *=*\"*\")
        value="${line#*\"}"
        value="${value%\"*}"
        case "$value" in
          '' | *[!0-9A-Za-z._-]*) return 1 ;;
        esac
        printf '%s' "$value"
        return 0
        ;;
    esac
    return 1
  done <"$1"
  return 1
}

# Builds briven from the source this action is part of and sets $bin.
build() {
  local source="${GITHUB_ACTION_PATH:-}" channel toolchain target
  if [ -z "$source" ] || ! [ -f "$source/../Cargo.toml" ] || ! [ -f "$source/../rust-toolchain.toml" ]; then
    stop 'the Briven source was not found next to this action'
  fi
  if ! command -v rustup >/dev/null 2>&1; then
    stop 'rustup was not found; install Rust with rustup in the job first, or pass "briven-bin"'
  fi
  # rust-toolchain.toml pins one release for a Windows host. A Windows runner
  # uses it as it is; any other runner uses the same release for its own host.
  channel="$(pinned_channel "$source/../rust-toolchain.toml")" ||
    stop 'rust-toolchain.toml does not pin a numbered Rust release'
  toolchain="${channel%%-*}"
  case "$toolchain" in
    '' | *[!0-9.]*) stop 'rust-toolchain.toml does not pin a numbered Rust release' ;;
  esac
  if [ "${RUNNER_OS:-}" = Windows ]; then
    toolchain="$channel"
  fi
  if ! has_toolchain "$toolchain"; then
    build_tool rustup toolchain install "$toolchain" --profile minimal --no-self-update ||
      stop 'the pinned Rust toolchain could not be installed'
  fi
  target="$temp/briven-action-target"
  # `rustup run` starts the cargo of the pinned toolchain itself. A `cargo`
  # on PATH need not be rustup's, and would then build with another release.
  set -- run "$toolchain" cargo build --release --locked --target-dir "$target" -p briven
  if [ "$https" = true ]; then
    set -- "$@" --features https
  fi
  # Cargo is started in the source folder, not in the job's working directory:
  # it reads `.cargo/config.toml` from the folder it is started in and from
  # the folders above, and a file of the repository under test must not
  # decide how Briven is built.
  (cd "$source/.." && build_tool rustup "$@") || stop 'Briven could not be built'
  bin="$target/release/briven"
  if ! [ -f "$bin" ]; then
    bin="$bin.exe"
  fi
}

if [ -z "$bin" ]; then
  build
fi
# A name without a folder would be looked up on PATH when it is started. It
# means the file of that name in the working directory, which is checked here.
case "$bin" in
  */* | *\\*) ;;
  *) bin="./$bin" ;;
esac
if ! [ -f "$bin" ] || ! [ -x "$bin" ]; then
  stop 'no briven binary: "briven-bin" does not name an executable file, or the build left none'
fi

# A folder of this use of the action, with a name that cannot be known in
# advance. It holds the summary and, for a moment, the history report.
work="$(without_secret mktemp -d "$temp/briven-check-XXXXXX")" ||
  stop 'a folder for the summary could not be created in RUNNER_TEMP'
summary="$work/summary.md"
report="$work/history.md"
# The characters that make the folder's name one of a kind. They go into the
# word that ends each pause of workflow commands below.
unique="${work##*briven-check-}"
case "$unique" in
  *[!A-Za-z0-9]*) unique="" ;;
esac

# A contract's path as the log and the summary show it: only when it consists
# of letters, digits and `._/-`. Anything else is replaced by the contract's
# position in the list, so that no text from a file name can act as Markdown,
# HTML or a workflow command. On a Windows runner a backslash separates
# folders and is shown as a slash. Elsewhere it is a character of a name like
# any other, and such a path is not shown.
display() {
  local path="$1"
  if [ "${RUNNER_OS:-}" = Windows ]; then
    path="${path//\\//}"
  fi
  case "$path" in
    '' | *[!A-Za-z0-9._/-]*) return 1 ;;
  esac
  if [ "${#path}" -gt 200 ]; then
    return 1
  fi
  printf '%s' "$path"
}

failed=0
index=0
rows=""
for contract in "${contracts[@]}"; do
  index=$((index + 1))
  if shown="$(display "$contract")"; then
    cell="\`$shown\`"
  else
    shown="contract $index (path not shown)"
    cell="$shown"
  fi
  printf '\n== contract %s of %s: %s\n' "$index" "$total" "$shown"
  set -- run "$contract"
  if [ -n "$base_url" ]; then
    set -- "$@" --base-url "$base_url"
  fi
  if [ -n "$allow_host" ]; then
    set -- "$@" --allow-host "$allow_host"
  fi
  if [ -n "$allow_env" ]; then
    set -- "$@" --allow-env "$allow_env"
  fi
  set -- "$@" --history "$history"
  # `briven run` prints the pointers of a contract, which are text that the
  # contract's author chose. While it runs, GitHub is told to read no workflow
  # command from the log, until a word that no contract can know in advance.
  token="briven-$unique$RANDOM$RANDOM$RANDOM$RANDOM"
  printf '::stop-commands::%s\n' "$token"
  code=0
  "$bin" "$@" || code=$?
  printf '::%s::\n' "$token"
  printf 'exit code: %s\n' "$code"
  case "$code" in
    0) word='passed' ;;
    1) word='assertion failed' ;;
    2) word='invalid or refused; nothing was sent' ;;
    3) word='could not be completed' ;;
    *) word='briven ended abnormally' ;;
  esac
  if [ "$code" -ne 0 ]; then
    failed=$((failed + 1))
  fi
  rows="$rows| $cell | $word | $code |"$'\n'
done

passed=$((total - failed))
tally="$total contract(s) run: $passed passed, $failed did not pass."
{
  printf '### Briven contract check\n\n'
  printf '| Contract | Result | Exit code |\n| --- | --- | --- |\n'
  printf '%s' "$rows"
  printf '\n%s\n' "$tally"
} >"$summary"
# The history report: what the saved results say about each contract. It is
# left out when it cannot be made or would not fit in a job summary.
if without_secret "$bin" history "$history" --format markdown >"$report" &&
  [ "$(without_secret wc -c <"$report")" -le 800000 ]; then
  printf '\n' >>"$summary"
  without_secret cat "$report" >>"$summary"
else
  printf '\nThe run history is not shown: it could not be read, or it is too long for a job summary.\n' >>"$summary"
fi
without_secret rm -f "$report"

if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
  without_secret cat "$summary" >>"$GITHUB_STEP_SUMMARY"
fi
if [ -n "${GITHUB_OUTPUT:-}" ]; then
  {
    printf 'failed=%s\n' "$failed"
    printf 'history-dir=%s\n' "$history"
    printf 'summary-file=%s\n' "$summary"
  } >>"$GITHUB_OUTPUT"
fi

printf '\n%s\n' "$tally"
if [ "$failed" -ne 0 ]; then
  exit 1
fi
