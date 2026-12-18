#!/usr/bin/env bash
# Runs every Briven demo scenario against a healthy and a regressed mock.
#
# Builds both binaries with the locked dependencies (unless --no-build). For
# each scenario, starts briven-mock on a free loopback port in the scenario's
# healthy mode and in the mode that breaks that scenario, runs the scenario's
# contract against each, stops the mock and prints the outcomes side by side.
# Exits 0 only when every healthy run exits 0 and every regressed run exits 1.
#
# The Stripe scenarios run the contracts/stripe-test pack against the local
# Stripe-shaped mock. Nothing here contacts Stripe or any other remote host.
#
# The binaries are taken from Cargo's target directory: CARGO_TARGET_DIR when
# it is set, target/ in the repository otherwise.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

if [ "${1:-}" != "--no-build" ]; then
  cargo build --locked -p briven -p briven-mock
fi
target_dir="${CARGO_TARGET_DIR:-target}"
cli="$target_dir/debug/briven"
mock="$target_dir/debug/briven-mock"
for binary in "$cli" "$mock"; do
  if ! [ -x "$binary" ] && ! [ -x "$binary.exe" ]; then
    echo "error: missing binary: $binary" >&2
    exit 1
  fi
done

# name|contract|healthy mode|regressed mode|secret variable (optional)
scenarios=(
  "amount changes on read|examples/invoice.contract.json|healthy|regression|"
  "idempotent replay|examples/payment-idempotency.contract.json|healthy|duplicate-replay|"
  "stripe amount integrity|contracts/stripe-test/payment-intent-amount.contract.json|stripe|stripe-amount-drift|STRIPE_TEST_KEY"
  "stripe idempotent replay|contracts/stripe-test/payment-intent-idempotency.contract.json|stripe|stripe-replay-duplicates|STRIPE_TEST_KEY"
  "stripe list uniqueness|contracts/stripe-test/invoice-item-pagination.contract.json|stripe|stripe-page-overlap|STRIPE_TEST_KEY"
  "stripe list completeness|contracts/stripe-test/invoice-item-pagination.contract.json|stripe|stripe-page-gap|STRIPE_TEST_KEY"
  "stripe invoice total|contracts/stripe-test/invoice-total.contract.json|stripe|stripe-invoice-total-drift|STRIPE_TEST_KEY"
)

# A fake key that only the local mock accepts. It is set for the briven process
# alone, so a real key in your environment is never read or sent by this script.
demo_key="sk_test_mock_briven_local_only"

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

# run_scenario MODE CONTRACT VARIABLE: start the mock, run the contract, stop
# the mock. Sets $code to the CLI exit code.
run_scenario() {
  local mode="$1" contract="$2" variable="$3" origin=""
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
    echo "error: briven-mock ($mode) did not report readiness" >&2
    exit 1
  fi
  local args=(run "$contract" --base-url "$origin")
  if [ -n "$variable" ]; then
    args+=(--allow-env "$variable")
  fi
  echo
  echo "== $mode: briven-mock at $origin"
  echo "> briven ${args[*]}"
  set +e
  if [ -n "$variable" ]; then
    env "$variable=$demo_key" "$cli" "${args[@]}"
  else
    "$cli" "${args[@]}"
  fi
  code=$?
  set -e
  echo "exit code: $code"
  stop_mock
}

rows=""
failed=0
for scenario in "${scenarios[@]}"; do
  IFS='|' read -r name contract healthy_mode regressed variable <<<"$scenario"
  echo
  echo "#### scenario: $name ($contract)"
  run_scenario "$healthy_mode" "$contract" "$variable"
  healthy=$code
  run_scenario "$regressed" "$contract" "$variable"
  broken=$code
  verdict="as expected"
  if [ "$healthy" -ne 0 ] || [ "$broken" -ne 1 ]; then
    verdict="UNEXPECTED"
    failed=$((failed + 1))
  fi
  rows+="$(printf '%-25s %-9s %-38s %s' "$name" "exit $healthy" "exit $broken ($regressed)" "$verdict")"$'\n'
done

echo
echo "== side by side (expected: healthy exit 0, regressed exit 1)"
printf '%-25s %-9s %-38s %s\n' scenario healthy "regressed (mock mode)" verdict
printf '%s' "$rows"
if [ "$failed" -ne 0 ]; then
  exit 1
fi
echo "demo passed: every scenario passes when healthy and is caught when regressed"
