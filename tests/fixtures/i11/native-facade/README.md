# QSL-4171 independent native I11 packet

Five complete native expected values are `initial-observation.expected.json`,
`retry-observation.expected.json`, `restart-observation.expected.json`,
`changed-amount-observation.expected.json` and
`wrong-subject-observation.expected.json`.

Each matching `*-descriptor.json` supplies the exact raw descriptor bytes.
`inputs/` is its complete raw admitted-input root. `*-listed-inputs.json`
enumerates its exact selected closure. Actual execution needs a separate fresh
owned history root; `history/` contains expected artifacts, never caller inputs.
`limits-configuration.json` fixes explicit native constructor limits.

`original-business-evidence.expected.json` is the full 24-field common business
value, repeated completely inside all five observations. The original refund
has its own full 11 component documents/payloads/preimages, bundle, lineage,
native query and native usage. The three prior query controls remain only
independently authored schema references under `reference-schema/`.

Read `field-proof.md` for derivation, source/ABI assumptions and the separate
outer FR-1046 gate. `source-provenance.json` identifies frozen git objects.
`checkpoint-summary.json` gives whole-value hashes and byte counts.
`completeness-assertions.json` records 212 packet-integrity assertions, not
native execution results. `SHA256SUMS` covers every other packet file.

The two Python files perform self-contained explicit-data composition and
integrity arithmetic only. Neither imports nor executes repository code.
No caller execution, native test PASS or qualification verdict is claimed.
