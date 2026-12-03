# Contributor guidance

Read this file, `README.md`, and the
owning issues before editing. This repository holds the cross-repository
integration tests for the Filament Specification Language (FSL).

## Hash / digest / pin antipattern: present, slated for removal

This repository still contains hashes, digests, SHAs, pins, checksum catalogs and
records that track files, versions or tools. That is an antipattern and it is slated
for removal. Do not introduce any new use of it. When you touch code or specs that
contain one, remove it as part of the change. Package versions
live in Cargo.toml / package.json and their lockfiles only; reports name the app
version they ran.

## Rules

- Complete the repository-wide `/specify` and owner-selected self
  `/spec-review` cycle for C10 through C14 before production implementation.
- First-party production, test, qualification, generator, validator, adapter,
  and audit code is Rust. Data fixtures and schemas are not executable paths.
- Keep composition separate from domain authority: consume FSL,
  TL, QObs, Protocol, Verification, IR, and codegen artifacts without duplicating
  their semantics.
- Preserve every independent domain disposition and provenance axis. Missing,
  incompatible, unsupported, stale, incomplete, refused, and failed are not
  successful Boolean results.
- Require an exact ecosystem lock for every composed run. Do not select ambient
  defaults, infer compatibility from graph reachability, or infer relationships
  from repository layout.
- Evaluators are pure. Only an explicitly authorized adapter may request an
  external effect, using stable request and idempotency identities; receipt and
  observed business effect remain distinct.
- Keep `publish = false`; use local tests only and do not add or dispatch hosted
  workflows without an explicit owner decision.
- Do not copy source material, fixtures, or schemas whose distribution rights are
  unresolved, before the first commit and on every import.
- Run `make fmt-check`, `make lint`, `make test`, `make build`, `make deny`, and
  `make audit-unsafe` before requesting review. The unsafe audit uses the
  Cargo Clippy lint through `make lint`.
