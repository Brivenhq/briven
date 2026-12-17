# Scenario: duplicate or missing items across pages (design only)

Status: proposal for founder review, 2026-12-16. Nothing here is implemented. Contract format v1, the runner and the mock are unchanged.

## The failure to catch

A list endpoint is split into pages. Under a regression, an item shows up on two pages (for example, an offset shifts after a concurrent insert), or an item appears on no page at all. Every page still returns HTTP 200 with the same JSON shape, and every item on it is individually valid:

```text
healthy     page 1: a b c    page 2: d e      total: 5
regressed   page 1: a b c    page 2: c e      total: 5   (c twice, d missing)
```

## What contract v1 can already do, and why that is not enough

- **Fixed paths only.** v1 paths are literal and have no query string, so a contract can only fetch pages addressed by path, such as `/items/pages/1` and `/items/pages/2`. It cannot follow `?page=2`, and it cannot follow a cursor taken from the previous response, because v1 has no dynamic paths. At most 10 pages fit in the 10-step limit. These are separate format limits. Lifting them is a separate decision from the operator below.
- **Known data only.** If the contract author knows the exact dataset, the existing operators already detect the regression: `json_equals` with `pointer: "/items"` and the full expected array on each page. That works for a fixture, but it breaks as soon as the data is not known in advance, which is the case that matters for a real API.
- **No relation across arrays.** `json_equals_capture` compares one value with one earlier value. No v1 operator can say "no element of this array appears in that array", and none can count elements. There is also no negation, so even "item 5 does not exist" cannot be written.

Detecting the property *without knowing the data* therefore needs at least one new operator.

## Smallest design: one operator, `json_items_unique`

One operator checks the union of this page's items and earlier pages' items. It checks that every item is identified by a key, that no key appears twice, and, optionally, that the number of distinct items equals an expected count.

```json
{
  "op": "json_items_unique",
  "pointer": "/items",
  "key": "/id",
  "from": [{"step": "page1", "pointer": "/items"}],
  "count_from": {"step": "page1", "pointer": "/total"}
}
```

| Field | Required | Meaning |
| --- | --- | --- |
| `pointer` | yes | RFC 6901 pointer to an array in this step's response. |
| `key` | yes | RFC 6901 pointer applied to each array element to identify it. `""` uses the whole element. |
| `from` | no, 0–9 entries | Arrays in earlier successful steps, as `{step, pointer}` pairs. The rules match `json_equals_capture`: earlier steps only, captures only from steps that passed. |
| `expected_count` | no | Integer from 0 to 100,000: the number of distinct items expected across all arrays. |
| `count_from` | no | `{step, pointer}` to an integer in an earlier step, for example page 1's `/total`. At most one of `expected_count` and `count_from`. |

The assertion passes only if all of these hold:

1. Every referenced value is an array.
2. Every element has a value at `key`.
3. All key values across the arrays are distinct. Equality is `json_equals` equality: type-sensitive, so `1`, `1.0` and `"1"` are three different keys.
4. If a count is given, the number of distinct keys equals it.

Duplicates break rule 3. Missing items break rule 4. One item duplicated while another is missing breaks rule 3, so the two cannot cancel each other out.

Fixed failure reasons, which never contain values, keys or indexes:

- `value is not an array`
- `an item has no value at the key pointer`
- `an item appears more than once`
- `item count differs from the expected count`
- the existing capture reasons when a `from` step has no captured body

Example contract for two pages. It is invalid today, because v1 rejects the unknown operator:

```json
{
  "version": 1,
  "id": "items-pagination",
  "target": "local-demo",
  "steps": [
    {"id": "page1", "method": "GET", "path": "/items/pages/1",
     "assertions": [{"op": "status_is", "expected": 200}, {"op": "json_exists", "pointer": "/items"}]},
    {"id": "page2", "method": "GET", "path": "/items/pages/2",
     "assertions": [
       {"op": "status_is", "expected": 200},
       {"op": "json_items_unique", "pointer": "/items", "key": "/id",
        "from": [{"step": "page1", "pointer": "/items"}],
        "count_from": {"step": "page1", "pointer": "/total"}}
     ]}
  ]
}
```

## Why this is the smallest design

- **One operator rather than two.** The obvious pair would be "disjoint from earlier arrays" plus "array length equals N". To detect a missing item, though, you have to compare the *sum* of lengths across pages with the total, which needs arithmetic that v1 deliberately lacks. A single operator over the union covers duplicates and missing items with no arithmetic and no expression language.
- **It reuses existing machinery.** The pointer syntax and validation, the capture rules (earlier, successful steps), JSON equality semantics and fixed sanitized reasons all already exist. Validation adds the new fields and a reference check for each `from` entry.
- **Bounded cost.** At most 10 steps of at most 256 KiB each are already the capture bound. The runner would retain array bodies from steps referenced in `from`, as it already does for `json_equals_capture`. Distinctness uses a hash set of each key's canonical serialization (serde_json without `preserve_order` writes object keys in sorted order). Floating-point negative zero would be normalized first, so `-0.0` and `0.0` agree with `json_equals`. The work is linear in the number of items.

## What it does not solve

- Query-string and cursor pagination: those need format changes for queries or dynamic paths (see the first section).
- Ordering across pages (for example, a sort order violated at a page boundary) needs a separate ordering operator.
- An incorrect `total`: if the server's own count is wrong, `count_from` agrees with the wrong count. A fixture or known dataset can use `expected_count`.
- Large lists: 10 pages of at most 256 KiB.

## Decisions needed before implementing

1. Is the property worth new contract surface, based on interview evidence?
2. Compatibility: does adding an operator keep `"version": 1`, or should it require a new format version? An older runner rejects the unknown operator as invalid, so it fails closed either way.
3. Whether to also allow query strings in paths, which most real pagination needs. That is a SPEC section 3 change.
4. If approved: add a mock mode with an overlapping page and a dropped item, plus tests for the duplicate, missing, both-at-once, non-array, missing-key and type-sensitive-key cases.
