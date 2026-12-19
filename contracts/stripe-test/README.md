# Stripe test-mode contract pack

Four format v2 contracts that check behavior of Stripe's API in **test mode**. They need no Stripe-specific code in Briven: each is a fixed list of requests to `api.stripe.com` with assertions.

**Status: run once against Stripe's test mode.** On 2026-12-18 the founder reported running all four contracts against Stripe's test mode with their own test key: each passed (exit 0). That is one run per contract on one account. No result of it is kept in this repository, and the automated tests use only Briven's Stripe-shaped mock (`briven-mock --mode stripe`).

On 2026-12-19 the founder added how long each of those runs took: `payment-intent-amount` 655 ms, `payment-intent-idempotency` 847 ms, `invoice-item-pagination` 1893 ms (2 pages), `invoice-total` 2091 ms. These are the founder's figures for that one run. Nothing in this repository can confirm them, and they say nothing about how long another run takes.

The contracts were written on 2026-12-17 from the author's knowledge of Stripe's public API documentation. The work was done without network access, so the documentation was not opened and nothing here was checked against its current text. A passing run shows that what the contracts assert held for that account on that day. It does not confirm what no assertion depends on, such as what a run leaves behind or how Stripe limits requests. [Assumptions](#assumptions-to-check-on-the-first-real-run) still lists everything the pack takes for granted.

## What each contract checks

| File | Requests | What must hold |
| --- | ---: | --- |
| `payment-intent-amount.contract.json` | 2 | Create a PaymentIntent for 2000 `usd`, then retrieve it by the returned ID. The retrieved `id`, `amount` and `currency` equal the created ones, and `livemode` is `false`. |
| `payment-intent-idempotency.contract.json` | 3 | Send the same create request twice with the same `Idempotency-Key` header. The replay returns the first response's `id` and `created`, not a second PaymentIntent. A retrieve by that ID succeeds. |
| `invoice-item-pagination.contract.json` | at most 10 | Create a customer and three invoice items. Listing them in one page returns exactly three distinct IDs. Listing them two per page, following `starting_after`, also returns exactly three distinct IDs: no item twice, none missing. |
| `invoice-total.contract.json` | 7 | Create a customer and invoice items of 1000, 2500 and 499, then a draft invoice that includes them. `subtotal`, `total` and `amount_due` are 3999 on creation and on retrieval, and the invoice has exactly three distinct lines. |

Every contract also asserts `livemode: false` on the first object it creates.

## Try it against the local mock (no key, no network)

This works in the default build. The key below is a fake that only the mock accepts.

PowerShell, from the repository root:

```powershell
cargo build --locked -p briven -p briven-mock
Start-Process -NoNewWindow .\target\debug\briven-mock.exe -ArgumentList '--mode','stripe','--port','8089'
$env:STRIPE_TEST_KEY = 'sk_test_mock_briven_local_only'
Get-ChildItem contracts\stripe-test\*.contract.json | ForEach-Object {
    .\target\debug\briven.exe run $_.FullName --base-url http://127.0.0.1:8089 --allow-env STRIPE_TEST_KEY
}
```

bash:

```bash
cargo build --locked -p briven -p briven-mock
./target/debug/briven-mock --mode stripe --port 8089 &
export STRIPE_TEST_KEY=sk_test_mock_briven_local_only
for contract in contracts/stripe-test/*.contract.json; do
  ./target/debug/briven run "$contract" --base-url http://127.0.0.1:8089 --allow-env STRIPE_TEST_KEY
done
```

Stop the mock when you are done (`Stop-Process -Name briven-mock`, or `kill %1` in bash). Restart it in a fault mode to see one contract fail while the others pass:

| Mock mode | Contract that fails | What changed, with the same status and JSON shape |
| --- | --- | --- |
| `stripe-amount-drift` | `payment-intent-amount` | Retrieval returns one minor unit more than was created. |
| `stripe-replay-duplicates` | `payment-intent-idempotency` | The `Idempotency-Key` is ignored, so the replay creates a second PaymentIntent. |
| `stripe-page-overlap` | `invoice-item-pagination` | A page starts with the cursor item instead of the item after it, so one item appears on two pages. |
| `stripe-page-gap` | `invoice-item-pagination` | A page starts one item too late, so one item is on no page and no item repeats. |
| `stripe-invoice-total-drift` | `invoice-total` | `total` and `amount_due` are one minor unit more than `subtotal`. |

`scripts/demo.ps1` and `scripts/demo.sh` run all of this in one command.

## Run it against Stripe test mode

You need:

- A Stripe **test-mode** secret key (`sk_test_…`), or better a restricted test key (`rk_test_…`) with write access to PaymentIntents, Customers, Invoice items and Invoices only. Briven refuses any other key shape for `api.stripe.com`, including `sk_live_…`, before it makes a request. It also refuses to send a key of this shape for a contract that declares any other host.
- A `briven` binary built with the `https` feature. That build compiles a C library (`aws-lc-sys`), so it needs a C compiler on `PATH`: for the pinned Windows GNU toolchain, MinGW-w64 GCC (for example the MSYS2 package `mingw-w64-ucrt-x86_64-gcc`); on Linux, `gcc` or `clang`; on macOS, the Xcode command-line tools. On the Windows verification machine this build was made with GCC 16.2.0 from MSYS2 UCRT64, without CMake or NASM. Linux and macOS builds have not been made in the project's own verification.

Put the key in the environment of your own shell. Do not paste it into a contract, a command line, a chat or a file in the repository. The prompts below do not show the key as you type or paste it, and it does not enter the shell history.

PowerShell:

```powershell
cargo build --locked -p briven --features https
$env:STRIPE_TEST_KEY = [System.Net.NetworkCredential]::new('', (Read-Host 'Stripe test key' -AsSecureString)).Password
.\target\debug\briven.exe run contracts\stripe-test\payment-intent-amount.contract.json --allow-host api.stripe.com --allow-env STRIPE_TEST_KEY
```

bash:

```bash
cargo build --locked -p briven --features https
read -r -s -p 'Stripe test key: ' STRIPE_TEST_KEY && export STRIPE_TEST_KEY
./target/debug/briven run contracts/stripe-test/payment-intent-amount.contract.json --allow-host api.stripe.com --allow-env STRIPE_TEST_KEY
```

Run the other three files the same way, one at a time. Each option is given once. `briven validate <file>` shows, without reading the key, what a run would reach, read and send:

```text
valid: contract `stripe-payment-intent-amount` with 2 step(s)
  format: v2
  target: remote, https://api.stripe.com (a run needs --allow-host api.stripe.com)
  secret: bearer token from environment variable STRIPE_TEST_KEY (a run needs --allow-env STRIPE_TEST_KEY)
  requests: at most 2
  steps:
    create: POST /v1/payment_intents
    retrieve: GET /v1/payment_intents/{id}
```

When you are done, remove the key from the shell: `Remove-Item Env:STRIPE_TEST_KEY` in PowerShell, `unset STRIPE_TEST_KEY` in bash.

### Reading the outcome

| Exit | Meaning |
| --- | --- |
| 0 | Every assertion passed. |
| 1 | Stripe answered and an assertion failed. The output names the step, operator and pointer, never the values. Look the request up in the Stripe Dashboard's request log to see what was returned. |
| 2 | Refused before any request: the reason and a hint are printed. |
| 3 | The run could not be completed: connection, TLS, timeout, or a list that could not be read to its end. The pages that were read were checked and nothing on them failed. |

A rejected key is **not** reported as a credential error. Stripe answers 401 or 403, which Briven sees as an ordinary response, so the first step fails `status_is` with `response status differs from the expected status` and exit 1. Briven never prints the status code or Stripe's error message. If the very first step fails this way, check the key and its permissions first.

Add `--format json` for the machine-readable result ([docs/result-format.md](../../docs/result-format.md)).

## What a run leaves behind

Format v2 can create but not delete, so each run leaves test-mode objects in the account. Nothing is confirmed, finalized, charged or sent to anyone.

| Contract | Objects created per run |
| --- | --- |
| `payment-intent-amount` | 1 PaymentIntent, never confirmed |
| `payment-intent-idempotency` | 1 PaymentIntent the first time; none on reruns while Stripe still remembers the key |
| `invoice-item-pagination` | 1 customer, 3 pending invoice items |
| `invoice-total` | 1 customer, 3 invoice items, 1 draft invoice |

Their names and descriptions start with `Briven`, so they are easy to find and delete in the Dashboard. Stripe's terms for test data and its retention were not reviewed for this pack.

## Assumptions to check on the first real run

Each of these is how the author understands Stripe's documentation, which was not re-read for this pack. Each could make a healthy API fail a contract if it is wrong for your account or API version.

1. Creating a PaymentIntent, customer, invoice item or invoice returns HTTP **200**, not 201.
2. A PaymentIntent can be created with only `amount`, `currency` and `description`.
3. A replayed request with the same `Idempotency-Key` and the same parameters returns the stored first response, including the same `id` and `created`.
4. `GET /v1/invoiceitems?customer=…` lists only that customer's items, takes `limit` and `starting_after`, and returns `{"object": "list", "data": [...], "has_more": …}`.
5. `POST /v1/invoices` with `pending_invoice_items_behavior=include` puts the customer's pending invoice items on the new draft invoice, and `auto_advance=false` leaves it a draft.
6. The invoice's `subtotal`, `total` and `amount_due` are all 3999. This assumes the account adds nothing: no automatic tax, default tax rates, discounts, customer balance or invoice settings that change a total.
7. `GET /v1/invoices/{id}/lines?limit=100` returns the three lines, each with a distinct `id`, and `has_more: false`.
8. The account can use `usd`.
9. The account's default API version is used. The pack sends no `Stripe-Version` header. To pin one, add `"allow_headers": ["Stripe-Version"]` to a contract and a `headers` entry to each step.
10. The three invoice items are created within about a second of each other. The pagination contract assumes Stripe lists them in a stable order, so that following `starting_after` neither skips nor repeats an item that shares a creation time with another.
11. A list reflects objects created just before it is requested. If Stripe's lists lag behind writes, the list steps fail on a healthy API.
12. Stripe accepts a request with no `User-Agent` header. Briven sends none.

Points 10 to 12 were raised by the code review, also from general knowledge of Stripe.

## Limits to know

- **The invoice total is a literal.** Briven has no arithmetic, so 3999 is the sum the author computed (1000 + 2500 + 499), not a sum the runner checks.
- **The idempotency key is fixed:** `briven-stripe-test-idempotency-v1`. Stripe keeps a key for at least 24 hours, so a rerun within that time replays the earlier run's response, and the contract still passes. If you edit that contract's request parameters, change the key as well (for example to `-v2`), or Stripe answers 400 for a reused key with different parameters.
- **The `Idempotent-Replayed` response header is not checked.** Format v2 has no response header assertions.
- **One run at a time per account.** Two runs of the idempotency contract at the same moment share the fixed key. Stripe is understood to answer 409 while the first request with a key is still in progress, which shows here as a `status_is` failure and exit 1. This was not verified.
- **A stored failure is replayed too.** Stripe is understood to store the result of a request once it has started executing, including a server error, and to replay it for the life of the key. If the first run with the fixed key hits such an error, reruns keep failing until you change the key's suffix. This was not verified.
- **Sequential only.** The pack does not test concurrent replays, and a passing run says nothing about live mode.
- At most 10 requests per contract, at least 250 ms apart, so a full pack run takes a few seconds and stays far below Stripe's test-mode rate limit.

## Where the mock is not Stripe

The mock exists to show each contract passing and failing. It is not evidence about Stripe. The code review compared it with what is generally known about Stripe; the Stripe side of this list was not checked against Stripe.

Looser than Stripe, so the mock could hide a mistake in a contract you write yourself:

- It accepts a PaymentIntent of 1 minor unit. Stripe has a minimum charge amount per currency.
- It checks no request header except `Authorization` and `Content-Type`, so a wrong `Stripe-Version` passes.
- Its IDs are sequential and each object's `created` is one more than the last, so two objects never share a creation time.
- It never answers 429 or a server error, and it applies no tax, discount or customer balance.
- A list filtered by an unknown customer is an empty list with status 200, and an invoice item for an unknown customer is a 404. Stripe is understood to answer 400 in both cases.

Stricter than Stripe, so it hides nothing: it refuses negative amounts, `ending_before` and `expand[]`, and it replays an idempotent request only when the parameters come in the same order.

None of this affects the four contracts as written.
