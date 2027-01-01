# filament-integration

[![Discord](https://img.shields.io/badge/Discord-Join%20us-5865F2?logo=discord&logoColor=white)](https://discord.gg/k8DVhuYBR2)
[![Filament](https://img.shields.io/badge/Filament-Specification%20Language-1F6FEB)](https://github.com/agent-ix/filament-spec-language)

filament-integration is the cross-repository integration test crate for the Filament
toolchain. It checks that the stages, each in its own repository, agree on the
bytes they pass to each other.

It pins every stage to an exact commit in one `Cargo.lock`. Its tests admit
checked FSL packages through Contract IR, pass supported scalar operations to
the code generator, compare generated native results with FSL's own runtime,
and run real proof and native paths.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-dark.svg">
  <img alt="The integration tests take a FSL source and its domain model through FSL's compiler into a checked package, read it with contract IR and feed it to the code generator, then compile and run what was generated. FSL's own runtime evaluates the same input, and the test passes only when the two verdicts agree." src="docs/images/hero-light.svg">
</picture>

## Getting started

The crate is not published. Clone it and run the tests:

```bash
git clone https://github.com/agent-ix/filament-integration
cd filament-integration
cargo test
```

The Rust toolchain named in `rust-toolchain.toml` installs itself on first use.
The Kani proof tests need an installed Kani and CBMC; the other tests need
nothing else.

## Tests

Each integration test file composes real producer and consumer APIs from the
locked repositories. The main groups:

| Group | Path it exercises |
| --- | --- |
| Bound export | FSL compilation, the driver's per-item binding export, code generation, and a real Kani scalar proof whose arithmetic mutant falsifies |
| Model owner admission | A FSL unit emitted as `checked-package/v2` bytes, read by Contract IR and passed to the code generator's scalar claim API |
| Generated oracle | Generated native operations compared with the original FSL bodies on results, locations, losses, charges and counters |
| Producer origin | Runtime identities originate in FSL source admitted by Contract IR |
| Monitor program | Runtime monitor program construction from identities of a live FSL producer, including adverse inputs |
| Temporal formula and observation revision | Instance-bound checked subjects become TL owner formulas, and historical observation bundles are admitted with exact membership and revision |

The plain-language description of each scenario is in `spec/integration/`, one
file per scenario with its objective, preconditions, procedure and expected
result.

### Example

The model-owner tests supply a domain document under `foreign/orders` while the
emitted unit selects `acme/orders`. Contract IR refuses the missing selected
import with `MissingImport`, locating it at the model-root owner's identity.

## Authorized effect adapter

`src/effect/` drives an approved FSL recommendation to one external effect
request. It never evaluates a protocol and acts only on a supplied
recommendation:

1. FSL analyze emits a typed recommendation, for example the `Advise` record of
   FSL's [protocol-recommendation example](https://github.com/agent-ix/filament-spec-language/tree/main/examples/protocol-recommendation).
2. A trusted human or policy approves that exact record for one occurrence
   (the result that emitted it and the workflow instance).
3. The adapter checks the approval and grant against its admitted
   `filament.effect-adapter/v1` manifest, derives the key and request from the
   occurrence, and commits a pending record before anything is sent.
   Only canonical admission constructs the manifest. The pending record
   retains its operation entry so a different observer, scope or set of
   required rights cannot replace the original terms on reopen. A history
   without those terms cannot be reopened.
4. It records each send attempt before sending and admits the transport's
   acknowledgement through one intake path. An accepted acknowledgement yields
   an FR-329 receipt that FSL analyze binds to the emitted recommendation.
5. The receipt records delivery only. Only an attributed domain observation
   can establish the business effect and advance the workflow.

For the example's `Review` protocol, the caller submits a separate origin
recording for the approved workflow instance. It binds the Auditor's
`Advise` and the Seller's `Apply` to the native prefix and keys the attempt
to the delivered request. The caller admits the result through the original
FSL analysis context and supplies that item with the exact documents selected
for the analysis. The adapter trusts that caller to preserve their provenance.
The transport cannot supply a verdict.

`EffectAdapter::observe` checks those documents against the approval and the
manifest observer. In the example the invocation must target the approved
counter and `inc` operation, and the observed change from 0 to 1 must agree
with both native states. The first matching observation commits an event,
adds the post snapshot reference to the receipt and makes that snapshot
available through `observed_snapshot` for the next run. The caller issues
a distinct current snapshot with an initialization anchor and the observed
model and populations. The original post snapshot stays unchanged. A replay
after reopen adds no event. Unsupported field shapes fail closed.

The original FSL Review example deliberately deadlocks. Its false `Blocked`
check immediately follows `Apply`, so the recording has a refuted control
obligation and cannot advance the adapter. The positive integration fixture
inserts a Seller event named `Noted` before that check. Its Boolean record
must be false and `Blocked` tests the record. The check stays pending until
the event and still deadlocks when it occurs. Both native analyses use this
variant and the recording stops after `Apply`. The roles, recommendation
and invocation are unchanged. A separate test uses the unmodified example
to verify that the refutation prevents advancement.

Each compensation goes through `authorize_compensation` with its own
approval. `recovered` requires FSL's recovered summary for the exact instance
and a bound compensation attempt for every dispatched compensation in that
instance, even when the reply is uncertain. A pending compensation that has
never been dispatched needs no coverage. If another actor handled every
compensation, the original observer's recovered summary still suffices.
An observer or instance mismatch returns a typed refusal. The query sends
no requests.

The adapter can only resend by the same request identity. A transport bound to
the manifest must apply at most one effect per identity, answer `in-flight`
while an identical first call is undecided, and refuse different content under
a held identity. A transport that cannot answer leaves the delivery uncertain
until a later resend.

## Version lock

`Cargo.toml` selects repository sources by branch, tag or revision. `Cargo.lock`
records the resolved commits and package identities. Shared model and kernel
types use matching source selectors. Some upstream repositories retain multiple
source identities.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/lock-dark.svg">
  <img alt="Repository sources and their dependency relationships in the version lock." src="docs/images/lock-light.svg">
</picture>

To update a dependency, adjust its manifest selector when needed, regenerate the
lock with Cargo, and run the focused tests for its consumers.

## Filament ecosystem

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/ecosystem-dark.svg">
  <img alt="The Filament repositories. The main chain runs from the standard, filament-specification, to the compiler, filament-spec-language, then filament-contract-ir, filament-contract-codegen and filament-contract-runtime. filament-spec-language also feeds filament-protocol, and filament-contract-ir feeds filament-analyze. filament-observation feeds filament-protocol and filament-mltl. Above the chain, filament-driver runs it, filament-integration tests it and filament-verification plans verification. Below it, shared libraries used throughout: filament-eval, filament-exact, filament-semantic-value, filament-walk, filament-canonical and filament-verification-contracts." src="docs/images/ecosystem-light.svg">
</picture>

## Building and testing

```bash
make fmt-check    # rustfmt
make lint         # clippy, warnings are errors
make test         # cargo test
make kani         # real Kani proof and mutation
make build        # benchmark build
make deny         # license check
make audit-unsafe # Clippy unsafe-block documentation gate
make ci           # all of the gates
```

The benchmark profile uses opt-level 3, thin LTO, and one codegen unit.
Cargo puts its artifacts in `target/benchmark` by default.

## Contributing and license

Contributions need a signed Contributor License Agreement; see
[CONTRIBUTING.md](CONTRIBUTING.md) and [CLA.md](CLA.md). Original content is
licensed under `AGPL-3.0-or-later`; see [LICENSE](LICENSE).
