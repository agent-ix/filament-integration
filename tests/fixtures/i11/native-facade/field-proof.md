# Independent complete native I11 expected values

This packet contains complete independently authored native `I11Observation`
values for initial, identical retry, pending/drop/new-caller/reopen, changed
amount and fresh wrong-subject cases. These are expected artifacts, not captured
caller output, execution evidence, a qualification verdict or provider approval.
No integration/Observation constructor, derive, read, query, adapter, transport,
store, consumer, semantic compiler or owner program was executed. No repository,
branch, dependency, provider or admission rule was changed.

`compose_explicit_facts.py` performs ordinary JSON rendering, SHA-256/JCS identity
arithmetic and the documented closed document/cost traversal on explicit typed
facts. It reads no source code and imports no repository implementation. It
does not infer a policy from runtime output. `check_completeness.py` verifies
the authored packet's structure and arithmetic only. Its 212 satisfied
assertions are not native test passes.

## Frozen contracts and normative basis

The exact native schema contract is integration
`535f9b0ba9c758d96c4db0a6cef1ae734ccab662`, `src/i11.rs`,
`src/i11/{model,store,facade,observation}.rs`. The handoff was read in full.
The original constructor arguments in `observation.rs::refund_request` and
`qualify_population` are fixture inputs; no function was invoked to obtain an
expected value. Native serialization is a permitted input describing data
shape, not proof of correct behavior.

Policy and behavioral expectations derive from the original QSL-4171
description, original RUN020 guide excerpt, `POLICY.md`, `INVARIANTS.md`, actual
FSpec FR-182/FR-329/interface_011/IT-078 and FSL FR-1061. Copies of those norms
and the issue description are retained under `norms/` and `provenance/`.
`source-provenance.json` records full git revisions, object ids and SHA-256 of
30 actual frozen source objects, including every native schema and SDK
authority module. The FSpec norm copy is exact
`deacd022950b0597ad4dae45f0c02a4c85750db8`; FR-1061 is exact receiving
`8bfa535480481a40f6d81d2e0c7b4608bc447b59`.

The public Observation SDK reference is
`9d37f8205874a70794a140e0185f2b186507e7e0`, canonical reference
`cfa18d4abcd14bf944d7c99e8eec8be5ccf0c860`. Actual read-only git comparison
`1e4c2d27729ca86d614c00e9961ffb6734f23855..9d37f8205874a70794a140e0185f2b186507e7e0`
reports only Cargo.toml and Cargo.lock. The prior independent RUN007 shapes,
public algorithms, full producer and typed schemas are therefore source
identical. Lossless copies of the independently authored schema references
are retained under `reference-schema/` so composition is self-contained.
Prior independent artifacts supply unchanged schema forms and
producer/configuration facts; no prior control record, population, component,
bundle, lineage or query identity is reused as an original refund identity.

The retained ABI proof qualifies only the stated Rust 1.100.0, ELF64,
little-endian x86-64 receiving profile: Joined=128 and Participation=136,
no-preserve_order serde_json with the documented matching fingerprint. It is
static compiled metadata, not observed semantic output and not a private
integration dependency selection. The new integration source remains
uncompiled/unqualified here.

## Original raw inputs and complete closure

`inputs/producer.json` is byte-identical to both the original supplied current
producer and RUN007's immutable producer. Every original seven-member attempt
file is copied losslessly for all five scenarios under `inputs/<scenario>/`.
The original raw T1 stays an input; it establishes no transport invocation.

Each `*-descriptor.json` is a complete canonical raw descriptor. Its exact byte
vector appears as `original_descriptor` in its complete expected observation.
Each `*-listed-inputs.json` follows native `references()` order and enumerates
all seven files per selected attempt and the raw producer, without inferred
nested reads. Initial and wrong-subject each list 8 inputs; retry, restart and
changed-amount each list 15. The complete raw closure is present in this packet.
All references are relative, have normal components and select regular files.
Invocation requires a separate existing fresh empty owned history directory;
the packet's expected history files are never staged as caller inputs.

Schedules are fixed before expected values are composed:

| Case | Operations and original attempt inputs |
| --- | --- |
| initial | authorize_reconcile(initial at 1) |
| retry | authorize_reconcile(initial at 1), authorize_reconcile(retry at 2) |
| restart | persist_pending_and_drop(initial at 1), reopen_and_reconcile(restart at 2) |
| changed-amount | authorize_reconcile(initial at 1), authorize_reconcile(changed-amount at 2) |
| wrong-subject | authorize_reconcile(wrong-subject at 1) in a fresh root |

`limits-configuration.json` fixes actual caller inputs, never a presumed
constructor default: I11 document 131072/history 1048576/events 16/calls 2,
authority owner_max (all 13 fields), query owner_max (all 6 fields), admission
records/members/relationships/required-relationships 1/1/1/0. All I11 configured
values are below its 1048576/8388608/256/16 clamps, so the effective values are
equal. Authority/query configured/effective owner_max values are separately
retained even though equal. No bounds or usage fields are omitted.

## Independent original refund construction

`original-constructor-facts.json` retains the complete explicit original input
facts: package native-linked-package/1, package:refund revision1 digest[1;32],
full current producer, source:payments, binding:refund, schema:refund/v1,
signal:refund, trigger:refund-request, Order order:O1, USD decimal12.00,
event10/ingestion11, anchor10, event-time clock revision1 uncertainty2,
relationship:O1-S1 to Shipment shipment:S1 and its Complete declaration extent.
Required relationships remain genuinely empty, with their bound zero.

The scope is the original complete window:O1 [0,30), sole member:O1, original
source list, completeness:O1 and progress:O1 dependencies, closure-definition:
windows with digest[4;32]. These are distinct from the prior control facts
member:refund:0, signed-integer1, shipment:boundary and [30,60), and from both
other two-record controls. They are neither T1 relabeled nor an FR-111
compensated-payment relationship.

All identity preimages are complete separate *.jcs artifacts. SDK
observation.rs:479/634 fixes record identity over the record without identity;
population.rs:313/398 fixes explicit-member and population identity; common.rs:
1312 fixes sorted JCS and SHA-256. The producer authority/configuration retain
their full original digest label and bundle/revision namespace. The original
record identity is
`sha256-jcs:ca14b24d4a5420a5831d01db204c4852f8ab1df02d53a459f5532536cdb1671a`.
Population is
`sha256-jcs:177ad74379950a3f718819c02dd59db3894e5b8ecc1a0d785384878ef1e471fd`.
`original-identities.json` records every other independently calculated identity.

`original-component-selections.json` fixes all independent constructor axes.
The real qualified-history Context basis is authority definition:qobs-owner,
revision1, digest[9;32], original scope/population, revision1, no predecessor.
Observation cutoff is ingestion-at-or-before40 on clock:event-time/revision1,
making ingestion11 on-time. Position ledger:O1 exposes the one original record
at position0. Partial is known {false:false,true:true} with [8,12], ingestion11.
Capture identity is capture:refund-amount. Progress/closure are Closed with
boundary lower0/upper29/carrier30/watermark30 and source:payments. Completeness
has the sole available member:O1 fact. Activation has the original present
trigger, decimal capture, actual independently identified four native proof
documents, activation/event [8,12], deadline[0,29], progress[30,30], cutoff[10,20].
The trigger is present, progress passes the deadline with required source
coverage, closure is closed and evidence complete: active/closed/covered/
closed/complete follow activation.rs:1015..1203. Overlap [8,12] versus [10,20]
gives uncertain lateness. Verdict and settlement are native nulls. Availability
requires and provides result:R1, with both dependency states Available.

## Every complete-v1 document, bundle and lineage

All eleven payloads and complete owner documents are separate
`original-<role>-payload.json` and `original-<role>.native.json` files. Clock's
payload is explicit as well. Envelope field order is actual owner order:
contract, identity, revision, authority, subject, payload, predecessor, limits.
Each `*-envelope-preimage.json` preserves the full ordered no-identity object.
common.rs:955/1300 hashes contract UTF-8, NUL and ordered preimage bytes.

The cost traversal follows common.rs:1550..1941 over authored JSON only. It
counts each object member/array item, maximum depth, encoded-string length and
role-specific collection count. Native semantic floors (population1, position1,
capture1, source1, bundle11 as applicable) are retained. Wire/hash/usage fixed
points use the documented bounded eight iterations. The resulting arithmetic
also reproduces every unchanged prior independent one-record component's
eight wire usage members; no product scanner was called. Complete 12-field
native usage remains alongside each document, including the four counters
omitted from the embedded eight-field envelope UsageWire.

Native documents order is observation,population,position,clock,partial,capture,
progress,closure,completeness,activation,availability, exactly the facade's
retained original order. Complete-v1 bundle order independently follows
bundle.rs's role ordering, which places activation before closure. The bundle
contains all 11 component tuples with raw document digest, revision and
identity; full typed embedded payloads; semantic subjects (object semantic keys
retain serde_json's sorted-map order); original canonical_document strings;
replacements/conflicts empty; complete bounds and usage. It is not publish_v2
or an empty-profile shortcut.

Bundle bytes total 36505. Its identity is
`sha256:fecb6525e7087722af5fc8f156293ffef4f0ff9c6fbc8a9d44cf1e68951b5d3e`.
Lineage retains the full original authority/subject, exact head identity,
revision1 and SHA-256 of those bundle bytes, direct_children[] and
max_direct_children10000. bundle.rs:1830/1842 defines its independent identity
preimage. Native lineage is 687 bytes, identity
`sha256:8f32b91d49e3d347ae0465552cd03fe58b645caed491c780226098b7158c3fbd`.
All full preimages, bytes and native usage are retained separately.

## Whole original native query and all seven usage members

All 21 independent query axes are present, including genuine capture and
activation component identities, the independently computed complete-v1
bundle/lineage, original population/member/window identities, Order-shipment
declaration, Source root, Order-kind/order:O1/Shipment-kind exact bytes,
signal:refund, OccurrencePreserving and Count(query:count-refunds,All).

There is one complete available member inside [0,30), exposed at position0,
whose binding/capture/activation agree and whose genuine causal relationship
matches the selected root/effect axes. Thus participation retains member:O1,
the original record identity and exact Shipment/relationship byte hex, true
predicate/inclusion, and Count1. Count/All does not parse decimal12.00 as an
integer and cannot substitute the refund amount for population cardinality.
query.rs:1198..1355 and 1430 onward define this closed path.

`original-query-accounting-proof.json` retains every length term. Input is
687 lineage + 36505 bundle + 968 selection = 38160. Work is entry1 + selected
fact traversals14 + required-source comparison1 + completeness-member1 + join9
+ participation1 + Count1 = 28. The one join scans all five record-like facts,
the one position, one capture and one activation capture. No insertion
comparison occurs for the sole member. Members/occurrences are 1/1; Count's
checked increment is not an arithmetic_step, so arithmetic_steps is truly 0.

Five per-row state lengths are [9,75,36,11,18], sum149. Receiving-profile state
is J128 + P136 + 2*149 = 562. This static ABI assumption is explicit, not a
universal golden. Exact native query bytes total 2311; native usage carries
six members and the outer actual native QueryUsage separately retains all
seven including output_bytes2311. The query identity is raw SHA-256,
`sha256:71c0aba72e5b7a08152677d0bfb20560ff526d68e842b9ba5e26113b8d980035`.

## Complete native steps, receipts and expected durable histories

The exact key is the JCS TEXT
`["fixture/refund-adapter/1","decision:D1","refund:RF1"]`, never a hash. D1,
integer1200 approved cents, original grant, Q1 and T1 are retained as complete
typed native objects. Every receipt has exactly the seven required FR-329
fields, contract_version filament.effect-decision/v1, and absent optional
effect_observation. All four lineage arrays are present. Original lineage is
empty; identical retry and resumed pending lineage have retries["2"] only.
No receipt alone establishes business effect.

The source schema's enum and event file format are native-owner choices. The
policy controls independently require refusal/no extra dispatch; exact535's
typed condition selection maps the changed immutable approved1200/request1201
contradiction to approved_request_mismatch before its existing-key check, and
grant O2 versus unchanged D1 O1 to authority_mismatch. These are fixture-native
I11RefusalReason labels, not universal FSL Code/Cause/locus claims. No required
universal precedence was inferred from the norms.

| Case/state | Ordered committed event kinds | Bytes/events/calls |
| --- | --- | --- |
| initial | pending, transport_call, received | 1262 / 3 / 1 |
| retry final | pending, transport_call, received, retry | 1292 / 4 / 1 |
| restart interruption | pending | 809 / 1 / 0 |
| restart final | pending, retry, transport_call, received | 1292 / 4 / 1 |
| changed-amount refusal | unchanged initial history | 1262 / 3 / 1 |
| wrong-subject refusal | empty | 0 / 0 / 0 |

Each expected file under `history/` has its canonical six-digit name, complete
JCS bytes and complete typed event duplicated in the corresponding whole
observation snapshot. The byte lengths above are JSON arithmetic over those
explicit events, not claimed measurements of an executed caller. Call counts
count actual transport_call records required by the normative operation
schedule; they are not inferred from supplied T1. A runtime must still perform
and retain those actions to compare successfully.

Initial expects durable Q1 before the actual local call and attributed T1.
Retry expects reuse of exactly Q1/T1 with one actual retry event and no second
call. Restart preserves the pending-only snapshot, then explicitly drops store
and caller and opens the same bytes in a new caller at2 before the first call.
It claims dropped-instance recovery, not OS/power-loss durability. Changed
amount retains the exact1201 refused attempt and unchanged D1/key/grant plus
all original committed Q1/T1 bytes. Wrong subject retains the complete O2 grant
and otherwise unchanged attempt in fresh empty history, before pending/call.

All five expected observations retain the complete original common business
evidence, four outer fields, all attempts and all ordered step snapshots. No
partial projection, missing fields, fake counters or generic frontend failure
is used. Empty counters in the fresh refusal and arithmetic_steps0 are justified
above. The raw wrong-subject grant is not replaced with a prior successful grant.

## Delivery boundary and remaining qualification work

`checkpoint-summary.json` records the five complete-value SHA-256 hashes and
lengths. `SHA256SUMS` covers the complete packet except itself. The original
independent RUN007 packet remains unchanged. No source/norm contradiction was
found in the five selected source contracts; the exact optional
effect_observation absence and all native nulls are preserved.

This completes independent native-facade artifact authoring for the five
requested cases. Official provider selection, integration compilation, real
native execution/comparison, focused tests and independent code review remain
root-owned qualification work. No whole-consumer, common-row, PASS or admission
change follows from these artifacts. Malformed, unavailable-provider and
operation-fault cases cannot satisfy either policy refusal.

Actual outer FSL FR-1046 binding still requires real SettledRun/items and
DocumentProvision context absent from the original packet. No DocumentSelection,
syntax span or upstream settled recommendation was fabricated here. That is a
separate host attribution gate; none of the complete native expected values
claims to discharge it.
