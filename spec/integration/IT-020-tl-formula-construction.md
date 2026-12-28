---
id: IT-020
title: "Construct a bounded TL owner formula from checked occurrences"
type: IT
relationships:
  - target: ix://agent-ix/filament-contract-ir/FR-350
    type: verifies
  - target: ix://agent-ix/tl-syntax/FR-292
    type: depends_on
  - target: ix://agent-ix/tl-mltl/FR-043
    type: depends_on
  - target: ix://agent-ix/filament-mltl/FR-006
    type: depends_on
---
# IT-020: Construct a bounded TL owner formula from checked occurrences

## Objective

Qualify the formula construction component of FR-350. This component is not a
validated projection and discharges no runtime totality, observation, history,
valuation, correspondence or result-join premise.

The construction input is the admitted package and checked subject and
classification issued by FSL. The output for this integration's finite-trace
slice is selected by the classification. A future-only clause emits the TL
Formula-v1 wire edition, `tl-syntax.formula/v1`, with semantic correspondence
`mltl.closed-trace/v1` or `mltl.online-prefix/v1` according to surrounding
closure. A bounded-past-only clause emits the TL Formula-v2 wire edition,
`tl-syntax.formula/v2`, with semantic correspondence
`mltl.origin-complete-history/v1`. Formula-v1 and Formula-v2 identify wire
editions; the `mltl.*` identifiers name distinct semantic correspondences.

This scope does not include FR-350's separate infinite-trace closed-past
mapping. FR-350 defines that route with the
`tl-syntax.formula-unbounded/v1` wire edition, an exact
`tl-syntax.lasso-trace/v1` input, and semantic correspondence
`mltl.infinite-trace/v1`, separate from both finite Formula-v1 and Formula-v2.
The Contract IR projection for that row is pending the versioned TL
lasso-request input and strict-reader prerequisite; IT-020 does not claim that
the current bridge can produce a lasso projection. A checker SHALL reconstruct its native inputs from checked
FSL owner data and original evidence; it SHALL NOT use this producer's
proposition map to select or reconstruct an occurrence, valuation, trace or
history.

## Target Integration

Authored FSL source → real checked-package emitter → strict IR admission → FSL
checked subject and classification → `construct_tl_formula` → actual finite
TL Formula-v1 or Formula-v2 constructor selected by the correspondence,
canonical encoding and strict owner reader.
Neither evaluator runs. The FR-350 closed-past lasso mapping is a separate
bridge slice, not an additional IT-020 construction target.

## Preconditions

The subject belongs to the actual supplied package instance and its supplied
classification equals complete owner reclassification under the supplied surrounding
closure, checked through `validate_mapping_binding`. Owner view construction,
reclassification and predicate validation have owner limits but no component work
receipt: their internal visits are explicitly excluded from component work claims.

## Inputs

The public component accepts package, borrowed subject, classification, surrounding
closure and `TlFormulaLimits`. Its successful value retains the original classification,
actual owner formula and canonical bytes, and ordered original checked predicate
handles associated with their TL proposition occurrences. Static Boolean admission
is not runtime totality. The component also retains one stable host-prepared
formula identity and explicit subformula/atom-equivalence labels for the
admitted immutable owner graph. These labels support downstream structural
preparation reuse across bindings; they never replace the ordered
occurrence-to-owner handles or authorize reads. Unsupported classifications
retain every owner dimension.
For event-position and fixed-sample false-extension source, FSL requires a closed
interval: `eventually holds(true)` returns native `TemporalCause::MissingInterval`
before any checked package, subject, classification or component exists. This
component selects only finite future Formula-v1 and finite bounded-past
Formula-v2 cases. The
infinite-trace closed-past lasso row described by FR-350 is outside IT-020;
IT-020 neither converts it to a finite Formula-v1 or Formula-v2 value nor
changes its owner
classification. Other infinite-trace cases that FR-095 classifies Unsupported
retain that owner classification and emit no component. No infinite-trace premise API is
promised by this component. Bounded endpoints outside the owner's u32 range
return a typed representability refusal.

## Test Procedure

1. IT-020-SC-01: Construct all available bounded future and past operators, constants
   and Boolean connectives. Both `tl_adapter` and `construct_tl_formula` call one
   shared mechanical occurrence builder in this integration boundary. The builder
   visits occurrence edges in left-to-right postorder, preserving repeated uses
   without occurrence deduplication, and assigns the same stable prepared
   formula, subformula, and atom-equivalence labels to both consumers.
   Caller-specific admission and correspondence classification remain in each
   caller. Finite future targets select
   Formula-v1 and their closed-trace/online-prefix correspondence; finite
   bounded-past targets select Formula-v2 and the origin-complete-history
   correspondence under
   both source false-extension profiles, including previous as once[1,1]. Compare
   exact operator/operand/interval rows and strict owner-read equality.
2. IT-020-SC-02: Reject a foreign instance or altered classification before formula
   construction. Retain Unsupported dimensions unchanged and original outstanding
   premises on successful formula components; return no successful full projection.
   Under each false-extension profile, unbounded source retains the native
   MissingInterval refusal before emission. The infinite-trace closed-past lasso
   mapping is outside this component and specified by FR-350, whose Contract IR
   projection is pending the TL lasso-request prerequisite; other
   infinite-trace unsupported cases retain their owner classification and emit no
   component.
3. IT-020-SC-03: Charge each component graph-entry scheduling visit and each emission
   visit before its action, and charge each occurrence node before scheduling. Defaults
   are max_nodes 65,536, max_work 4,294,967,296, max_bytes 16,777,216. Node limits count
   occurrences. Check nodes before work when both would fail at scheduling. Encode the
   actual owner Serialize implementation through a capped writer before invoking its
   canonical writer; reject before accepting the first excess byte. Exact limits admit,
   one less stops at setting+1, counters reset per call and errors expose no artifact.
   Serialization, owner constructor and strict-reader internal work remain owner work,
   not component visit work. No unbounded intermediate JSON encoding precedes the cap.
4. IT-020-SC-04: Preserve typed owner constructor/strict-reader/encoding refusals.
   Error codes are stable Copy catalog entries with a public code accessor.
5. IT-020-SC-05: The two consumers' exact occurrence rows, node order, operands,
   intervals and proposition slots are equal for reused nodes and repeated
   occurrences, and their prepared identity maps are equal. Two binding
   projections reuse immutable graph/property structure but retain distinct
   binding, capture, and dynamic execution-state identities. Reordering,
   deduplicating, omitting, or substituting an occurrence makes the shared
   builder or strict owner read fail before an artifact is returned. Neither
   caller delegates its own package, classification, clock,
   profile, closure, or representability admission to the builder.

## Expected Results

The focused real-producer target passes the component criteria. This is partial
FR-350/TC-461 evidence only. Full projection, request/history/valuation admission,
correspondence, native/TL joins and strict bridge readers remain Planned. Positions,
valuations, support and causes counters and full FR-350 AC-8 remain Planned.
