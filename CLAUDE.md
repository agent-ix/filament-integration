# filament-integration

Version-locked composition and integration runtime for Filament V1.

## Hash / digest / pin antipattern: present, slated for removal

This repository still contains hashes, digests, SHAs, pins, checksum catalogs and
records that track files, versions or tools. That is an antipattern and it is slated
for removal. Do not introduce any new use of it. When you touch code or specs that
contain one, remove it as part of the change. Package versions
live in Cargo.toml / package.json and their lockfiles only; reports name the app
version they ran.

## Commands

```bash
make fmt            # format with rustfmt
make fmt-check      # verify formatting (CI gate)
make lint           # clippy with -D warnings
make test           # cargo test
make kani           # real Kani proof and mutation tests
make build          # benchmark build
make clean          # cargo clean
make deny           # cargo deny check licenses
make audit-unsafe   # check unsafe-block documentation through Clippy
make ci             # fmt-check + lint + test + kani + deny + audit-unsafe
```

`make test` runs the composed FSL, contract IR, driver and codegen tests. The
real Kani proof and mutation controls run under `make kani` and `make ci`.

All checks are local. This repository intentionally has no hosted workflow, and
`publish = false` is part of its bootstrap contract.

## Safety scaffolding

- `deny.toml` allow-lists licenses and denies unknown registries/git sources
- The `undocumented_unsafe_blocks` Clippy lint runs through `make lint`; `make audit-unsafe` is its named alias.
- `rustfmt.toml` uses 100-char width and `StdExternalCrate` import grouping. Local checks fail on drift.
- `rust-toolchain.toml` selects the standardized Rust 1.100.0 compiler + rustfmt + clippy + llvm-tools.

## Layout

```
src/lib.rs             # crate root
src/effect/            # general authorized effect adapter (FR-182, FR-329, FR-835) and shared event-directory mechanics
src/i11/               # caller-owned I11 execution for the refund fixture policy
src/temporal/          # subject and classification boundary of the temporal bridge
definitions/           # native temporal correspondence definition
tests/*.rs             # one composition test binary per scenario family
tests/ir914_bound_export.rs       # FSL -> driver -> CG, with one export refusal (IR-914)
tests/fsl_model_owner_admission.rs # FSL checked-package/v2 -> IR -> CG (IT-012, IT-008, IT-010)
tests/dependency_cohort.rs         # one locked revision per first-party repository (IT-014)
tests/support/         # shared fixtures, FSL fixture lookup through Cargo metadata
tests/fixtures/        # I11 fixture inputs
spec/                  # requirements artifacts (from /spec-create-spec)
```
