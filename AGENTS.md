# sift 4

The engine of sift 4: a store of immutable segments under manifests, one pool that balances the stages of a sync, one
agent that holds the models for every engine of a user, search by exact words and by meaning, and a command line, an
HTTP and an MCP door over them. Its concept is [docs/README.md](docs/README.md): what it must do, the design and the
evidence. [docs/store.md](docs/store.md) names every file a store holds, its owner and when it is deleted;
[docs/gate.md](docs/gate.md) says how the gate works inside. What is owed is the open issues of the repository on
GitHub; `docs/status.md` reports on them. This file holds what to know before working here.

## Layout

Crates are layers, each using only those before it: `core` (no I/O), `plan` (the planner of the models, no I/O: which
model lies on which device and when it leaves, the ledger of a device's memory, the sizes of calls, what counts as
hung), `store`, `index`, `sched`, `proto` (the messages between engine, agent, model worker and convert worker), `start`
(process start, memory cap), `tls` (the link between two ends, plain or over TLS: whom a connection trusts and what a
door shows), `reach` (the outgoing connection: an address reached under one deadline, one bounded HTTP exchange),
`convert` (the convert worker: a file in, its documents out; the only user of the libraries for zip, mail and PDF),
`model` (model folder, tokenizer, what a model costs on a device), `fetch` (a provided package by its name, over HTTPS,
checked and resumable), `infer` (the session runtime, the packer, the `sift-model` program, which without a command is
a model worker; the only user of `ort`), `encode` (the engine's side of the agents: the links and the seam a sync or a
search calls a model through), `agent` (one agent a user and machine: it starts the model workers, holds the models as
the planner says and serves every engine of that user), `sync`, `search`, `engine` (home, collections, background
syncs, the models an engine uses, remote engines), `serve` (the doors: HTTP, MCP, their JSON, the client; and how an
engine finds, starts and ends the agent, with the shelf that fetches a model's files), `cli`. `testkit` holds the
fakes and the reference scorer that tests share. A model runs through ONNX Runtime 1.32.0 on the CPU, CUDA, TensorRT
or the RTX provider; the gate builds and tests the CPU form. `sift-model pack` builds a package from a published
model, and `sift-model engine` its TensorRT engine.

## Gate

`cargo xtask gate [STEP ...]` runs its steps, or those named, and fails if one fails: `format`, `sealed`, `tools`,
`lint`, `structure`, `layout`, `advisories`, `dependencies`, `features`, `vet`, `unused`, `secrets`, `history`,
`private`, `tests`, `linux`, `mutants`, `attack`, `package`, `packaged`. It needs the toolchain of
`rust-toolchain.toml`, the tools pinned in `xtask/src/tools.rs`, and two libraries: ONNX Runtime 1.32.0 named by
`ORT_DYLIB_PATH` and PDFium 8179 named by `PDFIUM_DYLIB_PATH` (on Windows also `ORT_DYLIB_PATH_LINUX` and
`PDFIUM_DYLIB_PATH_LINUX`, the Linux libraries as WSL sees them); the `tools` step says where to get them. Each fault
names its fix, and what a step checks is its code: `xtask/src/steps.rs` lists the steps, and the tables beside it say
what is allowed where.

- **The bar.** `cargo xtask bar` is what a commit has to pass: the cheap steps, every package held to structure, lint
  and full coverage, and the checks of what is staged. The hooks run it (`git config core.hooksPath hooks`). While
  something is staged, the working tree has to be what the commit will hold. Start it through `cargo xtask`.
- **A push** goes through `hooks/pre-push`, which reads what would leave for private words, machine paths and secrets.
  Fetch first; an address that does not answer refuses the push.
- **Private words.** `.git/info/private` is the owner's list of real data that must never be committed. It is his
  alone: an agent never prints or edits it and names a hit by its number. A made-up path of a machine stands only in
  the files `xtask/src/machines.rs` lists. Whether a public name may stand is the reviewer's judgment when it reads
  the diff; the owner's user name may stand as who made a commit.
- **Linux.** `linux` repeats lint, tests, `package` and `packaged` in WSL. It runs from the main checkout.
- **Turns.** A run that builds or tests takes the turn of the repository, which every worktree shares: a later run
  says whom it waits for and waits in line.
- **Tests.** The `tests` step judges lines only when every test passed. Tests run with `SIFT4_HOME` at
  `target/guard-home`. A test that starts `sift-model` or `sift-convert` finds it beside the test program or by
  `SIFT_TEST_MODEL` and `SIFT_TEST_CONVERT`: no test starts a build, so build the workspace first. A test waits for
  the threads it starts. The limit of ten seconds is against hangs and is never raised.
- **Proof** is owed per function, in `proof/ledger/<crate>.txt`: `mutants` runs the mutants of the functions that
  changed, and `attack` fails until the reviewer attests. A mutant that no test can tell from the original is first
  made visible (a value a test sets, a seam, a crash mode of the fakes); only what then remains is listed in
  `xtask/src/excused.rs` with the reason why no input can tell the two apart. That a test would be large, slow or
  dependent on scheduling is no reason.
- **The gate guards itself.** Its files are sealed in `proof/seal`, each crate's public interface is recorded in
  `proof/api/<crate>.txt`, its tests in `proof/expectations/<crate>.txt`. Only the reviewer changes them and records
  them again (`cargo xtask seal`, `api`, `sign`), saying why in the commit. A place that needs a leave (a wait without
  a deadline, a swallowed error, a field without a bound) stands in a table beside the steps (`xtask/src/allowed.rs`
  and its kin) with its reason and the hash of the code that the reason rests on, and lapses when that code changes.
  To renew an entry, read its reason against the code as it is now, mend the code or the reason where it no longer
  holds, put in the hash the fault prints and run `cargo xtask seal`. In a reason a function is written with its
  brackets or in backticks and a constant in capitals, so that the entry follows them.
- **The guard** runs before and after every tool call of a sub-agent and refuses what "Working as a sub-agent"
  forbids. A sub-agent's call during which a file of the gate changed is held until the reviewer deletes that agent's
  file under `held/`; so the reviewer changes the gate's files, and lands, while no sub-agent's call runs. If the
  guard's program is ever gone, every call of every session is refused: take the `hooks` block out of
  `.claude/settings.local.json` in an editor, run `cargo xtask seal` in a terminal and put the block back.

## What the gate refuses

Each fault names its fix. These are worth knowing before writing:

- **Size and shape:** a module over 400 lines (a line counts once for each 120 letters), a type over 10 methods, a
  function over 50 lines, 5 parameters, 10 paths or nesting 4; any comment, doc comments included; a tuple in a
  signature, a field or a type name; an error returned as text or as a boxed `dyn Error` (each crate has its error
  type); a name of a type or a constant defined twice, and logic written twice.
- **Architecture:** a crate using a later one, a module using one declared after it; a crate root that holds more than
  `mod` and `use` lines; I/O in `core`; `std::env`, `std::fs`, `std::thread`, `std::process`, the clock and each
  library outside the modules that own them (`xtask/src/owners.rs`, `xtask/src/bans.rs`); a dependency that
  `xtask/src/approved.rs` does not list for the crate; a build script or a configuration file beside the gate's own.
- **Robustness:** an attribute beyond the few that hold no code; a `cfg` that names anything but `windows` or `unix`;
  `unsafe` outside `crates/start/src/launch.rs`; a macro defined in the code, `include!` or a glob import; an
  assertion in product code; unchecked integer arithmetic and `as`; a wait without a deadline and an error turned
  into nothing, unless a table lists the place; a collection in a type that holds shared state, unless a constant
  that a test asserts bounds it; a channel without a capacity; a static with state inside; standard output and error
  below a program's edge; a public name that only its own code or tests mention.
- **Tests:** more than one test program in a crate (it is `tests/suite/main.rs`); `#[test]` outside `tests/`; a test
  without an assertion, or with one that holds for many values; a sleep or the real clock; a home set anywhere but
  through `sift_testkit::homes`; a real machine's path. A helper asserts for a test only under a name that begins
  with `assert_`. Generated text is compared with a golden file through `sift_testkit::golden::assert_golden`. Each
  entry point for untrusted input in `xtask/src/surfaces.rs` owes its property test of hostile input, drawn from
  `sift_testkit::seeded::Seeded`.
- **Docs:** a name in backticks in `docs/`, `AGENTS.md` or `README.md` that the code or the repository lacks; a file
  under `docs/` that no chain of links from `docs/README.md`, `README.md` or `AGENTS.md` reaches. A name of others is
  written without backticks.

The checks do not see everything: [docs/gate.md](docs/gate.md) lists what passes them unnamed, and the reviewer reads
for it.

## Style

Code reads as plain prose about the domain. Names are ordinary words of the problem, never abbreviations or type tags: a
type or a value is a noun (section, packer, progress), a function that acts is a verb (begin, flush, publish), one that
returns a value is named by what it returns, often an adjective or a past form (packed, fresh, behind). A name says what
something is for, not how it is built. Every number that means something is a named constant with its unit visible in
its value (`64 << 10`, `Duration::from_secs(30)`); limits, depths and deadlines live as constants beside the code they
bound.

Functions are short and do one thing; the happy path runs straight down, and the other paths leave early through `?`,
`let ... else` and early returns rather than nested blocks. Iterator chains and the combinators of options and results
(`map_or`, `filter`, `ok_or_else`) replace loops that only collect or test. State sits in structs with private fields,
built by a constructor and changed by methods that keep it valid; closed choices are enums, variation is data in tables,
and a trait appears only where a seam is real (a file, a clock, a model). Numbers change width only through checked
helpers, never `as`; time comes from an injected clock. Arithmetic on what a file or a peer said is checked and refused,
never saturated: saturating is for counts and spans. A limit is met by splitting a function, never by hiding a branch in
a chain. A drop only tidies: a type that can fail to close has a close that returns the error.

A constant bounds what must never run away: every queue has a bound, every wait a deadline against what no longer
answers. What a measurement can decide is measured, not written in: on which device a model runs, how long it stays,
how large a call is. A search has no budget and is never cut short for time.

Errors carry their cause and are passed on; the text that reaches a person is made at the edge and says, in one plain
sentence, what happened and what to do. Whatever matters to the person is said: a command that did what was asked ends
with success and names what it cut off or left undone, and a failure is for a fault. Modules hold one responsibility,
imports run from the standard library through foreign crates to the crate's own, and nothing is written twice: a second
use moves the logic into one function that both call. Prefer the simple, explicit form an experienced reader expects
over a clever one, and leave a file more consistent than you found it.

## Working as a sub-agent

- Change only the files your task names; never the gate's files or `proof/`. If a check seems wrong for your case,
  report the case; do not work around it. A place a table of leaves should list goes into your report with its
  reason. No new dependency: report the need.
- Never commit, stage, stash, reset, check out or restore, and never run `cargo xtask seal`, `api`, `sign`, `adopt`,
  `prove` or `attest`, nor `cargo xtask gate` without a step or with the steps `mutants` or `linux`, which write the
  ledger. Other agents may work in the same checkout: a file you did not change is not yours.
- A change and its tests come in one batch: write the change, then its tests, and see each new test fail once with
  the mended line broken. Where behaviour must stay, existing expectations stay unchanged.
- Check narrowly and print only failures: `cargo check -p sift-NAME`, `cargo clippy -p sift-NAME --lib --bins --locked`,
  `cargo xtask gate structure`, `cargo nextest run -p sift-NAME --locked`, `cargo fmt -p sift-NAME`. If cargo waits for
  a lock, another agent is building: wait.
- Fixtures are fictional: invented names, reserved example domains, no path of this machine.
- Report plainly: what changed, the commands run with their last lines, what is unverified or undone, and anything that
  looked wrong beyond your task. A test that fails is reported with its cause found (which line gives which value), not
  as a question.

## Working from the issues

An issue's title begins with its id (M2.05); its body gives the goal, where the code lies, the change, the tests and
when it is done, and names the issues it comes after.

- **Order:** take an issue of the earliest milestone whose predecessors are closed. Issues without open predecessors run
  side by side when they touch different crates.
- **Roles:** the session that works an issue is the reviewer of this file: it alone records (`cargo xtask api`, `sign`,
  `seal`, `adopt`, `prove`, `attest`), commits, pushes and merges. Work goes to the least model that does it well (the
  issue says a weak, a medium or a strong model); the reviewer checks what comes back and rewrites what falls short.
  Sub-agents never commit. While several sessions write at once, one of them runs every bar. For the questions of
  other sessions the reviewer decides as the owner would, records it, and puts before him only what it is unsure of
  or what is his alone.
- **Before a change lands** the reviewer reads its whole diff and judges it; a large change may get one quick read
  by a small model beside that. What is wrong or crooked inside the change is mended before it lands. No rounds
  of readers for one change: re-engineering that reaches beyond it is gathered and done together, in the read
  of whole crates before their proof (#599, #731, #743).
- **Landing:** one branch per issue, named by its id and cut from v4; one pull request into v4 that closes the issue and
  says the scenarios, what changed, the commands run with their last lines and what is unverified. The reviewer merges
  it once the bar has passed on its last commit, then removes the branch and its worktree. v4 takes changes only
  through pull requests: never into the default branch, no force push, and no tag or release without the owner. A
  change to `docs/status.md` rides in the pull request of the issue it reports.
- **Waiting for the owner:** an issue labelled as needing the owner says what it needs and waits for his answer in
  that issue; nothing in it is assumed. A crate new to the workspace needs his word, proposed with its licence, its
  last release and who maintains it; a crate the workspace already uses is listed for another crate by the reviewer.
  A release enters when it is seven days old. A crate without an imported audit is read, by readers on the small
  models and checked by the reviewer; C and assembly stay unread on trust in their makers, exempted with a note that
  says what was read. A fault found in another project's crate is reported to its makers once the reviewer has
  reproduced it and the owner has seen the text.
- **What is found on the way** (a defect, a gap, a number that misses its bar) is mended in the pull request at hand or
  becomes a comment on the open issue it belongs to; it becomes an issue of its own only where no open issue holds it
  and it is not mended at once.
- **Proof and measurement** come when the product's code has settled, one at a time. Before its mutation run a crate
  is read whole by single readers until a read brings no major finding, then by a panel of three to eight readers,
  each from another side (#599); mutation and attack follow (#195), and after that pass the step of the bar that
  refuses a commit while proof is owed (#180). A test of the gate is functional, deterministic and reliable; what
  measures speed is advisory, runs apart and fails no bar. Measurements stay as small as decides the question.
- **The machine:** at most four heavy jobs at once (a benchmark, a full gate, a mutation run); look at the load before a
  measurement. Nothing of the owner's machine or data goes into an issue, a pull request or a commit.

## What no check holds

- **Scope:** sift 4 serves the five musts of `docs/README.md`, and what sift 3 held beyond them stays out unless a test
  named in `docs/scope.md` admits it. No graphical interface; no Python anywhere. sift reads files with readers of its
  own and hands none to a library that reads many formats for it; `docs/documents.md` says what is not read yet.
- **Where it lives:** the public branch v4 of the sift repository on GitHub, beside sift 3 on its default branch. There
  is no CI for the time being: the gate runs on the developer's machine, and macOS is not checked. CI, also for macOS,
  and a scheduled advisory audit come later.
- **Hardware:** models run through ONNX Runtime alone, with no native code of the project's own. The planner, its
  ledger and the protocol name no maker of hardware: a device is a budget with price lists, and a maker shows only at
  the runtime's provider, the engine builder and the program that reads the driver. Users on macOS are kept in mind.
- **Where a model runs** (2026-12-29): on a card where it fits; on the processor only where no card can take it,
  where a card has proved slower at running it, or while a card is put aside after a failure. A model may lie on
  several devices where that serves the work, never a second time because a load runs late. A search goes before
  any work of a sync. A model worker is ended when its process has exited or shows no activity, never because a
  load took longer than one before it. A search does not wait out a load that runs long: it answers by words and
  says so, and a person sets nothing for it (#749).
- **Models:** every model is provided by the project as a package on Hugging Face, under the owner's account: private
  once its model is fixed, public on the owner's word. A user packs nothing, and the project publishes no engine bound
  to a GPU. A model's licence is permissive, unless no good model has such a licence. The model worker has no sandbox
  for now: when pins change, the reviewer looks at the fetched libraries for network libraries and watches one run
  for outside connections.
- **Telemetry:** sift and the libraries it loads send none.
- **Lints that are off** stand with their reasons in `Cargo.toml`: three of them by the reviewer, pending the owner.
