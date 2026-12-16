#!/usr/bin/env bash
# Runs the Invariant local demo: healthy mock, then regression mock.
#
# Builds both binaries with the locked dependencies (unless --no-build), starts
# invariant-mock on a free loopback port in each mode, runs
# examples/invoice.contract.json against it, prints the outcomes and stops the
# mock. Exits 0 only when healthy exits 0 and regression exits 1.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

if [ "${1:-}" != "--no-build" ]; then
  cargo build --locked -p invariant -p invariant-mock
fi
cli=target/debug/invariant
mock=target/debug/invariant-mock

work="$(mktemp -d)"
mock_pid=""
stop_mock() {
  if [ -n "$mock_pid" ]; then
    kill "$mock_pid" 2>/dev/null || true
    wait "$mock_pid" 2>/dev/null || true
    mock_pid=""
  fi
}
trap 'stop_mock; rm -rf "$work"' EXIT

summary=""
failed=0
for case in healthy:0 regression:1; do
  mode="${case%%:*}"
  expected="${case##*:}"
  "$mock" --mode "$mode" --port 0 >"$work/ready" &
  mock_pid=$!
  # The mock prints its origin only after it has bound the port. Wait for a
  # complete line (up to 10 s).
  origin=""
  for _ in $(seq 100); do
    if [ "$(wc -l <"$work/ready")" -ge 1 ]; then
      origin="$(head -n 1 "$work/ready" | tr -d '\r')"
      break
    fi
    kill -0 "$mock_pid" 2>/dev/null || break
    sleep 0.1
  done
  if ! [[ "$origin" =~ ^http://127\.0\.0\.1:[0-9]+$ ]]; then
    echo "error: invariant-mock ($mode) did not report readiness" >&2
    exit 1
  fi
  echo
  echo "== $mode: invariant-mock at $origin"
  echo "> invariant run examples/invoice.contract.json --base-url $origin"
  set +e
  "$cli" run examples/invoice.contract.json --base-url "$origin"
  code=$?
  set -e
  echo "exit code: $code"
  stop_mock
  verdict="as expected"
  if [ "$code" -ne "$expected" ]; then
    verdict="UNEXPECTED"
    failed=$((failed + 1))
  fi
  summary+="$(printf '%-10s exit %s (expected %s) %s' "$mode" "$code" "$expected" "$verdict")"$'\n'
done

echo
echo "== outcomes"
printf '%s' "$summary"
if [ "$failed" -ne 0 ]; then
  exit 1
fi
echo "demo passed: healthy exit 0, regression exit 1 (1000 created, 1001 retrieved)"
