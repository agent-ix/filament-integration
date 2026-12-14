# QSL-4171 independent native I11 packet

Five complete native expected values are `initial-observation.expected.json`,
`retry-observation.expected.json`, `restart-observation.expected.json`,
`changed-amount-observation.expected.json` and
`wrong-subject-observation.expected.json`.

Each matching `*-descriptor.json` supplies the exact raw descriptor bytes.
`inputs/` is its complete raw admitted-input root. `*-listed-inputs.json`
enumerates its exact selected closure. Actual execution needs a separate fresh
owned history root. `limits-configuration.json` fixes explicit native
constructor limits.

Each observation repeats the full common business value. The original refund
has its own component documents, bundle, lineage, native query and native usage.

Read `field-proof.md` for derivation, ABI assumptions and the separate outer
FR-1046 gate. No caller execution, native test PASS or qualification verdict is
claimed.
