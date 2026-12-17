#!/usr/bin/env bash
# Runs every Invariant demo scenario against a healthy and a regressed mock.
#
# Builds both binaries with the locked dependencies (unless --no-build). For
# each scenario, starts invariant-mock on a free loopback port in healthy mode
# and in the mode that breaks that scenario, runs the scenario's example
# contract against each, stops the mock and prints the outcomes side by side.
# Exits 0 only when every healthy run exits 0 and every regressed run exits 1.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

if [ "${1:-}" != "--no-build" ]; then
  cargo build --locked -p invariant -p invariant-mock
fi
cli=target/debug/invariant
mock=target/debug/invariant-mock

# name|contract|regressed mode
scenarios=(
  "amount changes on read|examples/invoice.contract.json|regression"
  "idempotent replay|examples/payment-idempotency.contract.json|duplicate-replay"
)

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

# run_scenario MODE CONTRACT: start the mock, run the contract, stop the mock.
# Sets $code to the CLI exit code.
run_scenario() {
  local mode="$1" contract="$2" origin=""
  "$mock" --mode "$mode" --port 0 >"$work/ready" &
  mock_pid=$!
  # The mock prints its origin only after it has bound the port. Wait for a
  # complete line (up to 10 s).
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
  echo "> invariant run $contract --base-url $origin"
  set +e
  "$cli" run "$contract" --base-url "$origin"
  code=$?
  set -e
  echo "exit code: $code"
  stop_mock
}

rows=""
failed=0
for scenario in "${scenarios[@]}"; do
  IFS='|' read -r name contract regressed <<<"$scenario"
  echo
  echo "#### scenario: $name ($contract)"
  run_scenario healthy "$contract"
  healthy=$code
  run_scenario "$regressed" "$contract"
  broken=$code
  verdict="as expected"
  if [ "$healthy" -ne 0 ] || [ "$broken" -ne 1 ]; then
    verdict="UNEXPECTED"
    failed=$((failed + 1))
  fi
  rows+="$(printf '%-24s %-9s %-32s %s' "$name" "exit $healthy" "exit $broken ($regressed)" "$verdict")"$'\n'
done

echo
echo "== side by side (expected: healthy exit 0, regressed exit 1)"
printf '%-24s %-9s %-32s %s\n' scenario healthy "regressed (mock mode)" verdict
printf '%s' "$rows"
if [ "$failed" -ne 0 ]; then
  exit 1
fi
echo "demo passed: every scenario passes when healthy and is caught when regressed"
