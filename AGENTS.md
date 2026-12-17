# sift 4

The engine of sift 4, built from the concept `2026-12-17-sift-v4-concept.md`: a store of immutable segments under
manifests, one pool that balances the stages of a sync, exact word search, and a command line over them.

## Gate

`cargo xtask gate` runs every check and exits non-zero if one fails; `cargo xtask gate STEP ...` runs the steps named:
`format`, `lint`, `structure`, `dependencies`, `unused`, `secrets`, `tests`, `package`, `packaged`.

It needs on the path: the toolchain of `rust-toolchain.toml`, `cargo-llvm-cov`, `cargo-nextest`, `cargo-deny`,
`cargo-machete` and `gitleaks`. Mutants of changed logic: `cargo mutants --in-diff FILE`.

## Layout

Crates are layers, each depending only on those before it (`xtask/src/layers.rs`): `core` (no I/O), `store`,
`index`, `sched`, `sync`, `search`, `cli`. `testkit` holds the fakes and the reference scorer that tests share.
[docs/store.md](docs/store.md) names every file a store holds, its owner and when it is deleted.

## Decisions on record

- The owner, 2026-12-17: a local repository for now, no remote and no CI. The gate therefore has no CI lint and no
  scheduled advisory audit.
- Pending the owner's approval: the lints `missing_errors_doc` and `missing_panics_doc` are off (`Cargo.toml`), as
  they demand a doc comment on every public function.
- Not measured: cyclomatic complexity (clippy measures cognitive complexity only) and types on platforms other than
  the host (their targets are not installed here).
