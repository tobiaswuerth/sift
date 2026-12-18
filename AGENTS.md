# sift 4

The engine of sift 4: a store of immutable segments under manifests, one pool that balances the stages of a sync,
search by exact words and by meaning, and a command line, an HTTP and an MCP door over them. Its concept is
[docs/README.md](docs/README.md): what it must do, the design, the evidence and the order of work.

## Gate

`cargo xtask gate` runs every check and exits non-zero if one fails; `cargo xtask gate STEP ...` runs the steps named:
`format`, `sealed`, `tools`, `lint`, `structure`, `dependencies`, `unused`, `secrets`, `private`, `tests`, `linux`,
`mutants`, `attack`, `package`, `packaged`. `linux` runs the lint and the tests with full coverage again on Linux
(through WSL from a Windows host, cached in `~/.cache/sift4-target`), so code for `unix` is held to the same bar. `tools` holds every tool below to the version `xtask/src/tools.rs` pins; `private`
fails when a file that would be committed holds a word listed, one per line, in `.git/info/private` (kept out of
the repository; `LICENSE` names the owner on purpose).

It needs on the path: the toolchain of `rust-toolchain.toml`, `cargo-llvm-cov`, `cargo-nextest`, `cargo-deny`,
`cargo-machete`, `cargo-mutants` and `gitleaks`.

| Command | Does | Who |
|---|---|---|
| `cargo xtask bar` | The steps a commit must pass (`BAR` in `xtask/src/steps.rs`): the cheap steps, plus `ratchet`, which holds the packages of `RATCHET` (`xtask/src/ratchet.rs`) to the structure, the lint and their tests with full coverage. A package joins the ratchet once it is clean and is never taken out. The commit hook runs it, once per state of the working tree | Anyone; `git config core.hooksPath hooks` turns the hook on in a clone |
| `cargo xtask debt` | Per crate: functions never mutated, never attacked | Anyone |
| `cargo xtask seal` | Records the hashes of the gate's own files in `proof/seal`; the step `sealed` fails when one differs | The reviewer |
| `cargo xtask api` | Records each crate's public names in `proof/api/<crate>.txt`; the structure step fails when a name is added or removed | The reviewer |
| `cargo xtask sign` | Records each crate's tests and golden files in `proof/expectations/<crate>.txt`; the structure step fails when a recorded one changes or goes away (new ones are free) | The reviewer, saying why in the commit |
| `cargo xtask adopt PACKAGE` | Starts a crate's ledger: every function of today counts as inherited | The reviewer |
| `cargo xtask prove PACKAGE` | Mutates the inherited functions of a crate and records those whose mutants were all caught | The reviewer |
| `cargo xtask attest PACKAGE BY` | Records that an agent of another model attacked the crate as it stands | The reviewer |

**Proof for changed functions only.** `proof/ledger/<crate>.txt` holds one line per function: the hash of its text
when its mutants were last all caught, the hash when it was last attacked, and its name. A function that is new or
whose text changed is owed: `mutants` runs `cargo mutants` on the owed functions alone and records them when no
mutant survives; `attack` fails until the reviewer attests. A hash that starts with `~` is debt inherited when the
crate was adopted; it passes the gate and is burnt down by `prove`, and by every run of `mutants`, which also mutates
five inherited functions chosen from the tree's fingerprint and records those whose mutants were all caught. A package is named by its folder, as
`crates/store`.

**The gate guards itself.** Its own files (`SEALED` in `xtask/src/seal.rs`: `xtask/`, `hooks/`, `.claude/`,
`.cargo/`, `.config/`, the root `Cargo.toml`, `clippy.toml`, `deny.toml`, `rustfmt.toml`, `rust-toolchain.toml`,
`AGENTS.md`) are sealed. `.claude/settings.local.json` (per machine, not tracked) calls `target/debug/xtask guard`
before a tool runs: it refuses a sub-agent that writes to a sealed file or to `proof/`, commits, moves branches,
undoes files or signs off proof. After `cargo clean`, any `cargo xtask` command builds it again.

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

Beside layers, sizes (module 400 lines, type 10 methods, function 50 lines, 5 parameters, 10 paths, nesting 4),
dead names and duplicates, the `structure` step fails on:

- any comment in a Rust source, doc comments included (`xtask/src/comments.rs`);
- a tuple in a signature, a field or a type name: they are structs with named fields (`xtask/src/shapes.rs`);
- an error returned as text: each crate has its error type, and its text is made where it is shown
  (`Failure` in store, `Refusal` in search, `WorkerFault` in encode, `Fault` in engine and above);
- a type or a constant name defined twice in the workspace: a name means one thing;
- a function that returns nothing and is named by a participle: one that only acts is named by a verb (`publish`,
  `attach`, `sweep`), one that returns a value by what it returns;
- a crate root (`lib.rs`, `main.rs`) that holds more than `mod` and `use` lines (a program's root also holds
  `fn main` and its allocator); a module that uses a module declared after it: the `mod` lines of a root or of a
  module folder run from the lowest module to the highest, so reading them top to bottom is the architecture; a
  module file that no `mod` line declares (`xtask/src/levels.rs`);
- `std::env` outside the command line: the environment is read there and passed in (`xtask/src/bans.rs`);
- a result dropped with `.ok();` outside the files listed there (teardowns and log lines); `let _ =` is denied
  everywhere, so a result is acted on or passed on;
- a way around a check: `#[allow]`, `#[expect]`, `#[ignore]`, `#[cfg(test)]`, `#[path]`, `cfg_attr`, a skipped
  format, mutant or coverage, and `unsafe` anywhere but the one block of `crates/cli/src/start.rs`;
- a condition other than `#[cfg(windows)]`, `#[cfg(not(windows))]`, `#[cfg(unix)]`, `#[cfg(not(unix))]`;
- an assertion in product code (it returns an error), and a `#[test]` outside `tests/`;
- a crate manifest that names a dependency other than with `workspace = true`, does not take the workspace's lints
  whole, or changes how the crate is built or tested (`xtask/src/manifests.rs`);
- a dependency that `xtask/src/approved.rs` does not list for that crate;
- in product code, a wait without a deadline (`recv()`, `wait`, `join()`, `accept()`, an unbounded `channel`,
  `TcpStream::connect`) and an error turned into nothing (`.ok()`, `let Ok(..) else`, `if let Ok(..)` without
  `else`, `Err(_)`, `unwrap_or_else(|_| ..)`), unless `xtask/src/allowed.rs` lists the place with its reason
  (`xtask/src/hazards.rs`);
- a function of three statements or more that repeats another but for its names;
- a name in backticks in `docs/`, `AGENTS.md` or `README.md` (a type, a constant, a path of this repository, a
  `sift_` path) that the code or the repository does not hold;
- a surface of `xtask/src/surfaces.rs` (an entry point for untrusted input) without its named property test of
  hostile input;
- a public name added or removed, or a recorded test or golden file changed, without the reviewer's record
  (`cargo xtask api`, `cargo xtask sign`). A test compares generated text with a golden file through
  `sift_testkit::golden::assert_golden`, which leaves the new text beside it as `NAME.new` for the reviewer;
- in tests (`xtask/src/trials.rs`): more than one test program in a crate (it is `tests/suite/main.rs` with the
  others as its modules); a test without an assertion; an assertion that holds for many values (`.is_ok()`,
  `.is_some()`, `!x.is_empty()`, `matches!(x, Some(_))`); a sleep, `Instant::now`, `SystemTime::now`;
  `#[should_panic]`. A helper whose name starts with `assert_` counts as an assertion. In tests and the test kit, a
  program is pointed at a home only through `sift_testkit::homes` (`APPDATA`, `HOME`, `XDG_`, `SIFT4_HOME`,
  `env_clear`, `env_remove` appear nowhere else), and no literal path of a real machine appears.

Tests never use the home of the environment: cargo sets `SIFT4_HOME` to `target/guard-home` (`.cargo/config.toml`),
and the `tests` step fails if that folder appears.

## Style

Code reads as plain prose about the domain. Names are ordinary words of the problem, never abbreviations or
type tags: a type or a value is a noun (section, packer, progress), a function that acts is a verb (begin,
flush, publish), one that returns a value is named by what it returns, often an adjective or a past form
(packed, fresh, behind). A name says what something is for, not how it is built. Every number that
means something is a named constant with its unit visible in its value (`64 << 10`, `Duration::from_secs(30)`);
limits, depths and deadlines live as constants beside the code they bound.

Functions are short and do one thing; the happy path runs straight down, and the other paths leave early through
`?`, `let ... else` and early returns rather than nested blocks. Iterator chains and the combinators of options
and results (`map_or`, `filter`, `ok_or_else`) replace loops that only collect or test. State sits in structs
with private fields, built by a constructor and changed by methods that keep it valid; closed choices are enums,
variation is data in tables, and a trait appears only where a seam is real (a file, a clock, a model). Numbers
change width only through checked helpers, never `as`; time comes from an injected clock, every wait has a
deadline, every queue a bound.

Errors carry their cause and are passed on; the text that reaches a person is made at the edge and says, in one
plain sentence, what happened and what to do. Modules hold one responsibility, imports run from the standard
library through foreign crates to the crate's own, and nothing is written twice: a second use moves the logic
into one function that both call. Prefer the simple, explicit form an experienced reader expects over a clever
one, and leave a file more consistent than you found it.

## Working as a sub-agent

These hold for every agent that is given a task here by another agent.

- Change only the files your task names. Never the gate's own files (listed above) and never `proof/`. If a check
  seems wrong for your case, do not work around it: report the case.
- Never commit, stage, stash, reset, check out or restore; never run `cargo xtask seal`, `api`, `sign`, `adopt`,
  `prove` or `attest`. A place that `xtask/src/allowed.rs` should list goes into your report with its reason. Other agents work in the same folder: a file you did not change is not yours to undo.
- A check is met, never switched off. No new dependency: report the need.
- Test first where behaviour changes; where it must stay as it was, the existing expectations stay unchanged.
- Run narrow checks while you work and print only what fails: `cargo check -p sift-NAME`,
  `cargo clippy -p sift-NAME --lib --bins --locked`, `cargo xtask gate structure`,
  `cargo nextest run -p sift-NAME --locked`. Format only your crate: `cargo fmt -p sift-NAME`. If cargo waits for
  a lock, another agent is building: wait. The guard of `.claude/settings.local.json` refuses a write to the
  gate's files through the edit tools and through the shell; what slips past is caught by the `sealed` step and
  undone by the reviewer.
- Fixtures are fictional: invented names, reserved example domains, no path of this machine.
- Report at the end, plainly: what changed, the commands you ran with their last lines, what you did not verify,
  what you could not do, and anything in the code that looked wrong beyond your task.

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
  a phrasing (`docs/evidence.md` 13).
- The owner, 2026-12-18: commits are made along the way while the tests are written anew.
- The owner, 2026-12-18: no comments in the sources, as none can be enforced and the code is to speak for itself;
  the gate fails on any. The lints `missing_errors_doc` and `missing_panics_doc` are off for that reason
  (`Cargo.toml`): they demand a doc comment on every public function.
- The owner, 2026-12-18: architecture is reviewed and refactored before the tests are written anew; the code is
  written as if the gate ran at each step.
- The owner, 2026-12-18: the command line starts the engine on Windows through `windows-sys` (Microsoft's binding)
  and one `unsafe` block in `crates/cli/src/start.rs`, because the standard library of the pinned toolchain cannot
  start a process that inherits no handle. `unsafe_code` is therefore denied, not forbidden, and that block alone
  expects it.
- The owner, 2026-12-18: the HTTP door and client move onto `hyper` with `tokio`, `hyper-util` and
  `http-body-util`, and every JSON shape onto `serde` derive, as wire types of `sift-serve` converted to and from
  the engine's types; the reviewer writes that change itself. The MCP door
  stays sift's own, over typed messages, unless the owner chooses the SDK `rmcp`.
- The owner, 2026-12-18: crate roots are thin and the order of `mod` lines is the hierarchy of modules (rustfmt
  keeps it: `reorder_modules = false`), in roots and module folders alike.
- The owner, 2026-12-18: mutation and attack are steps of the gate, owed for new and changed functions; what a
  crate held when its ledger began is inherited debt, burnt down in the hardening pass.
- The owner, 2026-12-18: work goes to the least model that does it well (Haiku or Sonnet, Opus rarely); the
  reviewer checks every result and rewrites what falls short. Sub-agents never commit.
- Off, with the reviewer's reasons and pending the owner's approval: the lints `redundant_pub_crate` (it
  contradicts `unreachable_pub`), `significant_drop_tightening` (it proposes changes that do not compile or
  that release a lock too early) and `unused_result_ok` (the gate allows `.ok();` in listed files only).
- Known limit: a sync keeps 16 bytes in memory for every path it has listed, so its memory grows with the number of
  documents (1.6 GB at 10^8).
- Not measured: types on platforms other than the host (their targets are not installed here).
