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
`search`, `engine` (the home, the engine over several collections, background syncs, the model slots, the port to
remote engines), `serve` (the doors: HTTP, MCP, their JSON, the client, remote engines over HTTP), `cli`. The GPU
worker is built inside the Visual Studio build environment with
`cargo build --release -p sift-infer --features cuda`; the gate builds and tests the CPU form. `testkit` holds the
fakes and the reference scorer that tests share. [docs/store.md](docs/store.md) names every file a store holds, its
owner and when it is deleted.

## Conventions the gate holds

Beside layers, sizes, dead names and duplicates, the `structure` step fails on:

- any comment in a Rust source, doc comments included (`xtask/src/comments.rs`);
- several values packed into one tuple parameter, and a tuple under a type name: they are structs with named fields;
- an error returned as text: each crate has its error type, and its text is made where it is shown
  (`Failure` in store, `Refusal` in search, `WorkerFault` in encode, `Fault` in engine and above);
- a type or a constant name defined twice in the workspace: a name means one thing;
- `std::env` outside the command line: the environment is read there and passed in (`xtask/src/idioms.rs`,
  `bans.rs`).

A function that only acts is named by a verb (`publish`, `attach`, `sweep`); one that returns a value by what it
returns.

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
- The owner, 2026-12-18: sift reads office files, PDF, mail and scans itself, with a reading model of its own on
  TensorRT (`docs/documents.md`); a ranking model is part of a search and is chosen by a screen on TensorRT; the
  model leaves the GPU after five idle minutes. `sift` and `sift-model` stay two programs, shipped together.
- The owner, 2026-12-18: the code of the concept is written in bulk first and its tests follow, written by a
  cheaper model and reviewed; no tests or gate runs while a benchmark is timing. Nothing is committed before the
  gate is green.
- The owner, 2026-12-18: the ranking model is Horizon multilingual-reranker-base, reading the best 20 passages of
  a phrasing and the best 50 for a `compact` call (`docs/evidence.md` 13).
- The owner, 2026-12-18: commits are made along the way while the tests are written anew.
- The owner, 2026-12-18: no comments in the sources, as none can be enforced and the code is to speak for itself;
  the gate fails on any. The lints `missing_errors_doc` and `missing_panics_doc` are off for that reason
  (`Cargo.toml`): they demand a doc comment on every public function.
- The owner, 2026-12-18: architecture is reviewed and refactored before the tests are written anew; the code is
  written as if the gate ran at each step.
- Pending the owner's approval: `winsafe` 0.0.19 as a direct dependency of the command line on Windows. It starts
  the engine without inherited handles, which the standard library cannot do in the pinned toolchain; the other
  way is `windows-sys` and one `unsafe` block.
- Known limit: a sync keeps 16 bytes in memory for every path it has listed, so its memory grows with the number of
  documents (1.6 GB at 10^8).
- Not measured: cyclomatic complexity (clippy measures cognitive complexity only) and types on platforms other than
  the host (their targets are not installed here).
