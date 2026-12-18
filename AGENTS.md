# sift 4

The engine of sift 4: a store of immutable segments under manifests, one pool that balances the stages of a sync,
search by exact words and by meaning, and a command line, an HTTP and an MCP door over them. Its concept is
[docs/README.md](docs/README.md): what it must do, the design, the evidence and the order of work.

## Gate

`cargo xtask gate` runs every check and exits non-zero if one fails; `cargo xtask gate STEP ...` runs the steps named:
`format`, `lint`, `structure`, `dependencies`, `unused`, `secrets`, `tests`, `package`, `packaged`.

It needs on the path: the toolchain of `rust-toolchain.toml`, `cargo-llvm-cov`, `cargo-nextest`, `cargo-deny`,
`cargo-machete` and `gitleaks`. Mutants of changed logic: `cargo mutants --in-diff FILE`.

## Layout

Crates are layers, each depending only on those before it (`xtask/src/layers.rs`): `core` (no I/O), `store`,
`index`, `sched`, `proto` (worker messages), `model` (model folder, tokenizer), `infer` (the forward passes and the
`sift-model` binary; the only user of the tensor library), `encode` (the engine's side of a worker), `sync`,
`search`, `serve` (the home, the engine over several collections, background syncs, the HTTP and MCP doors, remote
collections), `cli`. The GPU worker is built inside the Visual Studio build environment with
`cargo build --release -p sift-infer --features cuda`; the gate builds and tests the CPU form. `testkit` holds the fakes and the reference scorer that tests share.
[docs/store.md](docs/store.md) names every file a store holds, its owner and when it is deleted.

## Decisions on record

- The owner, 2026-12-17: a local repository for now, no remote and no CI. The gate therefore has no CI lint and no
  scheduled advisory audit.
- The owner, 2026-12-17: remote workers and remote collections stay in sift 4; no graphical interface. A worker
  therefore speaks one protocol over any byte stream, with tensors inside the message.
- The owner, 2026-12-17: build the functions first; mutation runs and adversary passes are owed in a later hardening
  pass. A first mutation run was stopped at 219 of 981 mutants (192 caught, 9 survived in `cli/shown.rs`,
  `core/passages.rs`, `core/score.rs`, `core/rows.rs` and `core/markup.rs`).
- The owner, 2026-12-17: the licences ISC and Zlib are allowed and nine crates may appear in two versions
  (`deny.toml`), as the tensor library's and the tokenizer's trees need.
- The owner, 2026-12-17: tests may be written by cheaper models (Sonnet) and are reviewed before they are committed.
- The owner, 2026-12-18: Rust stays. sift 4 serves five musts (`docs/README.md`); what sift 3 held beyond them is
  left out unless a test named in `docs/scope.md` admits it. The concept lives in `docs/` and replaces the concept of
  2026-12-17.
- The owner, 2026-12-18: the model is voyage-4-nano at 1,024 dimensions, run through TensorRT on NVIDIA GPUs;
  passages aim at 200 words and hold 400 at most (`docs/evidence.md`).
- Pending the owner's approval: the lints `missing_errors_doc` and `missing_panics_doc` are off (`Cargo.toml`), as
  they demand a doc comment on every public function.
- Known limit, to be lifted together with merges: a snapshot holds the whole catalog and every content's hash in
  memory and rebuilds both at each publish, so opening and publishing cost time and memory in proportion to the
  number of documents.
- Not measured: cyclomatic complexity (clippy measures cognitive complexity only) and types on platforms other than
  the host (their targets are not installed here).
