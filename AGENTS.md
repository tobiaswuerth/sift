# sift 4

The engine of sift 4: a store of immutable segments under manifests, one pool that balances the stages of a sync,
search by exact words and by meaning, and a command line, an HTTP and an MCP door over them. Its concept is
[docs/README.md](docs/README.md): what it must do, the design, the evidence and the order of work.

## Layout

Crates are layers, each using only those before it: `core` (no I/O), `store`, `index`, `sched`, `proto` (worker
messages), `start` (process start, memory cap), `tls` (certificates: whom a connection trusts and what a door
shows), `reach` (the outgoing connection: an address reached under one deadline, one bounded HTTP exchange),
`convert` (the convert worker: a file in, its documents out; the only user of the libraries for zip, mail and PDF),
`model` (model folder, tokenizer), `fetch` (a provided package by its name, over HTTPS, checked and resumable),
`infer` (the session runtime, the packer, the `sift-model` program, the only user of `ort`), `encode` (the engine's
side of a worker), `sync`, `search`, `engine` (home, collections, background syncs, model slots, remote engines),
`serve` (the doors: HTTP, MCP, their JSON, the client), `cli`.
`testkit` holds the fakes and the reference scorer that tests share. A model runs through ONNX Runtime 1.32.0
(`session.rs` holds that seam) on the CPU, CUDA, TensorRT or the RTX provider; the gate builds and tests the CPU
form. `sift-model pack` builds a package from a published model, and `sift-model engine` its TensorRT engine.
[docs/store.md](docs/store.md) names every file a store holds, its owner and when it is deleted.

## Gate

`cargo xtask gate [STEP ...]` runs every check, or the steps named, and fails if one fails: `format`, `sealed`, `tools`,
`lint`, `structure`, `layout`, `advisories`, `dependencies`, `features`, `vet`, `unused`, `secrets`, `history`,
`private`, `tests`, `linux`, `mutants`, `attack`, `package`, `packaged`. It needs the toolchain of
`rust-toolchain.toml`, the tools pinned in `xtask/src/tools.rs`, and two libraries: ONNX Runtime 1.32.0 named by
`ORT_DYLIB_PATH` and PDFium 8179 named by `PDFIUM_DYLIB_PATH` (on Windows also `ORT_DYLIB_PATH_LINUX` and
`PDFIUM_DYLIB_PATH_LINUX`, the Linux libraries as WSL sees them); the `tools` step says where to get them, refuses
settings of the user's own cargo configuration that change what is built, and says when the hooks git runs are not the
tree's or when `info/attributes` lies in the git folder, which hides a text from the scans as a line `-diff` does.
`linux` repeats lint, tests, `package` and `packaged` on Linux, then runs the mutants of the functions that only Linux
builds and records them in the ledger (WSL from a Windows host, and from the main checkout, since git inside WSL cannot
follow a worktree that Windows made). The gate tool works on the checkout it is started in. `private` refuses a file
that holds a word of `.git/info/private`, kept outside the repository, or a path of a machine (a folder on a drive or in
a home), but for the made-up ones of the files `xtask/src/machines.rs` lists. It also reads the commits that no remote
branch holds, and their messages; a commit message is held to private words, machine paths and secrets. Each of the two
public files may hold the one word that `PUBLIC` in `xtask/src/private.rs` names by its hash. `history` reads the
history of HEAD, not of other branches, and the marker that silences the scanner is ignored. `vet` requires a recorded
audit of every dependency version (`supply-chain/`). It reads a copy of `supply-chain/` under `target/vet-store`, which
the step makes anew each time, since the tool writes its store anew even when it only checks. `vet` also judges the
store itself: the exemptions keep to their recorded number, which only falls, each with a note that says why and, for a
crate with a build script or a macro, what of it was read and what was not; every crate comes from crates.io and is
seven days old by the registry's own date; no feature is on by which the runtime's binding downloads or copies
libraries; and no approval in `xtask/src/approved.rs` is idle. `cargo xtask census CRATE` says what a reader of a new
dependency has to look at. `advisories` asks the crate index anew and fetches the advisory database, and when both
succeeded writes the time into `sift-advisories/fetched` of the git folder, a file it owns and that stays;
`dependencies` checks against the local copies without the network, says how old they are and fails once they are older
than seven days, the bound `deny.toml` gives the tool itself, when their time is unknown or still to come, and when a
crate has no entry in the index. A bar that this tree passed already asks `dependencies` again, since a day can change
its answer. `features` builds no program: it asks cargo which features each crate gets when a shipped program is built
alone and when the workspace is tested, for each platform that is built, and fails where a program lacks one that the
tests have, unless `xtask/src/features.rs` lists the difference with the reason why it changes nothing the program runs;
an entry that no program needs any more is a fault too. `layout` refuses an entry of the top folder that
`xtask/src/layout.rs` does not list, one of a crate's folder beside its manifest, `src/` and `tests/`, and a file under
`docs/` that no document links, on the tree; the bar does the same on what is staged. `package` empties its folder,
builds the programs with the builder's folders rewritten (`--remap-path-prefix`, and on Windows `/d1trimfile` for C
code, which Microsoft does not document; both in this step alone), holds the PDF library and its licence texts to their
hashes, and fails on a file that does not belong there, a folder of a machine or a private word in what is packed; in a
program a private word counts where it stands as a whole word of readable text, narrow or wide. It writes the notices of
what the programs are built from: every licence file a crate holds, also beside code it brings along in a folder of its
own, and the Rust project's own notice of the standard library; a crate of the parcel that is no member, a survey
without a graph and a licence file without text fail it, and so does a text that is no UTF-8, unless `LATIN` in
`xtask/src/notices.rs` names it with its hash as one in Latin-1. Beside the package it writes `target/package.record`
(`package-unix.record` on Linux), the hash of the tree, the version of the C compiler and the hash of each file, when
the step passes; the next `package` run writes it anew. `packaged` refuses a package whose record does not fit, and runs
the smoke tests on a copy outside the repository, with a bare environment. The `tests` step clears what an earlier run
measured, and judges lines only when every test passed and each left its measures; otherwise it says so and names no
line. A line counts as run once one process ran it. A test waits for the threads it starts, since a process that ends
inside a call can lose the proof of a line. `cargo xtask bar` runs the cheap steps, the ratchet (the packages of
`RATCHET` in `xtask/src/ratchet.rs`, held to structure, lint and full coverage; a clean package joins and never leaves,
and the bar names a member of the workspace that is missing) and the checks of what is staged; the commit hook runs it,
`hooks/pre-merge-commit` runs it for a merge, `hooks/commit-msg` reads the message, and `hooks/pre-push` reads the tree
and the commits that leave for private words and the history for secrets (`git config core.hooksPath hooks`). A tree
that passed the bar is stamped in the git folder of its checkout: on a stamped tree the bar still runs the steps that
look beyond the tree (`tools`, `guard`, `dependencies`, `history`, `private`, `staged`, `staged-secrets`), and a tree
that changed while the bar ran is neither passed nor stamped. While something is staged, the bar refuses, naming each
file, if a tracked file differs from the index or an untracked file that is not ignored lies in the tree, so that what
is tested is what is committed: a part of a folder can no longer be committed without setting the rest aside. A test
that starts `sift-model` or `sift-convert` finds it beside the test program, where a build of the workspace puts it, or
by `SIFT_TEST_MODEL` and `SIFT_TEST_CONVERT`, which the mutation step sets: no test starts a build.

Runs take turns. A run with a step that builds or runs tests (`alone` in `xtask/src/steps.rs`: each kind of check says
it; so the bar, unless this tree passed it already) and the commands `prove` and `mutants` first take the turn of the
repository: files in the git folder, beside the guard's copy, which every worktree shares and which the system frees
when their holder ends, however it ends. A run on Windows and one started by hand inside WSL keep each other out. A run
that finds the turn held says who holds it and for how long, takes its place in the line, which no later run passes, and
waits for up to forty minutes for each run before it. What a run starts holds the turn too: when a run is killed and its
build or its tests go on, the next run says so and waits until they have ended. A gate that a step starts goes ahead
under the run that waits for it. The gate owns the files there: `sift-turn/lock`, which is the turn, `sift-turn/line-1`
to `sift-turn/line-15`, the places behind it, and `sift-turn/started`, which the started programs hold, are empty and
stay; `sift-turn/holder` is written when a run takes the turn (through `sift-turn/holder.writing`, which a run killed in
that moment leaves) and removed when the run ends in order. A run that was killed leaves its `holder`; the next run
writes its own. Every program the gate starts is made in `xtask/src/children.rs`, which keeps from it the variables by
which git tells a commit's hook which repository it is in: git and gitleaks alone keep them. It gives every program the
toolchain of `rust-toolchain.toml`, takes out of its environment the variables that sway what a tool builds or says, and
waits for it under a deadline (`xtask/src/waits.rs`), after which the gate ends it with all it started and fails naming
the step.

Proof is owed per function: `proof/ledger/<crate>.txt` holds each function's hash when its mutants were last all caught
and when it was last attacked; a function is hashed without its blanks, but for those inside a string or a character. A
new or changed function is owed: `mutants` builds `sift-model` and `sift-convert`, asks the tool which mutants the owed
functions hold and runs those; a function is recorded only if each was caught, excused or refused by the compiler, and
one that was not tried or not built leaves it owed; the step fails while one survives; `attack` fails until the reviewer
attests (`cargo xtask attest PACKAGE BY`). A hash marked `~` is debt from when the crate was adopted (`cargo xtask adopt
PACKAGE`); every `mutants` run burns down five of them, and `cargo xtask prove PACKAGE` mutates everything one package
owes or inherited. `cargo xtask debt` shows what is left. A package is named by its folder. A mutant no test can tell
from the original is listed in `xtask/src/excused.rs` with its reason and the function's hash: a run passes only if
exactly the listed ones survive, and an entry lapses when its function changes, and says by its `occurrence` which of
several equal mutants it means, counted from the top of the function. A reason says why no input can tell the two apart;
that a test would be large, slow or dependent on scheduling is no reason.

The gate guards itself. Its files (`SEALED` in `xtask/src/seal.rs`) are sealed in `proof/seal`; each crate's public
interface, signatures included, with what its types promise (their derives, the traits they implement with the bounds,
which methods of a trait have a default), in `proof/api/<crate>.txt`, its tests, their helpers, the test kit and the
golden files in `proof/expectations/<crate>.txt`. The record of a crate's tests holds their helpers, tables, types and
`mod` lines too, but no imports; a crate with tests and no record is a fault. Only the reviewer changes them and records
them again: `cargo xtask seal`, `api`, `sign` (saying why in the commit); these commands, `adopt` and `attest` hold
`target/recording.lock` of their checkout while they write, and refuse while another holds it. `.gitattributes` stands
at the top alone and is sealed, since a line `-diff` hides a text from the scans that read git's patches.
`.claude/settings.local.json` runs the guard before every tool call, from the copy that `cargo xtask seal` places in the
git folder; the app copies that file into each worktree it makes, so a session started there runs under it too. The main
session passes at once; where the guard cannot be started, breaks off or takes longer than five seconds, the call is
refused, the main session's as well. For a sub-agent it judges a call by the places it writes to: it refuses a write to
those files, to `proof/` and to `.git/`, and a change of a folder that holds them, wherever a change of folder, a glob
or a link leads there; every git and every `gh` command but the reading ones; the reviewer's commands of the gate tool;
a call it cannot read to its end; and a tool it does not know. The tools it knows are listed in `xtask/src/guard.rs`:
`READERS` pass, `DOERS` are judged by their command or their path. It holds every tree of the repository to this,
whichever built it, and refuses a write or a deletion outside them, by a file tool or a plain shell command (a
redirection, `cp`, `mv`, `rm`, `mkdir` and their PowerShell forms, also behind `xargs`, `find -exec` or `bash -c`), but
in the scratch folder of a session, a folder `scratchpad` three below the system's temporary one. A target named by a
variable and what a started program or a script file writes are beyond it. `cargo xtask seal` places the guard from the
main checkout alone; in a worktree it writes the seal and says so. `sift-guard/placed` holds the hashes of the program
and of the sources it was built from, and the bar's step `guard` fails where they differ from what lies there and in
`xtask/src` of the main checkout, except in a tree that has other sources of its own; `sift-guard/xtask.writing` is what
a seal that was cut short leaves. If the guard's program is ever gone, every call of every session is refused: take the
`hooks` block out of the settings file in an editor, run `cargo xtask seal` in a terminal and put the block back. A
worktree under `.claude/worktrees/` is a sub-agent's own, but for the gate's files in it.

## What the gate refuses

Each fault names its fix. In short:

- **Size and shape:** modules over 400 lines, a line counting once for each 120 letters, types over 10 methods (those
  for a trait of the workspace count), functions over 50 lines, 5 parameters, 10 paths (tests left out) or nesting 4;
  any comment, doc comments included; a tuple in a signature, field or type name, or a tuple struct or variant of two
  fields; an error returned as text or as a boxed `dyn Error` (each crate has its error type: `Failure` in store,
  `Refusal` in search, `WorkerFault` in encode, `Fault` above; the two programs make their text in the files that
  `ANY_ERROR_ENDS` of `xtask/src/owners.rs` lists); a type or constant name defined twice; a function that only acts
  whose name begins or ends in a past form (`published`, `published_rows`), though a noun is not told from a verb; a
  function that repeats another but for its names (trait impls, functions under three statements and tests left out);
  logic written twice.
- **Architecture:** a crate using a later one; a crate root holding more than `mod` and `use` lines (a program's also
  `fn main` and its allocator); a module using one declared after it (the `mod` lines of a root or module folder run
  from the lowest module up); an undeclared module file, among the tests too; a module root inside its folder (it lies
  beside it, named like it) or a folder that holds one module, among the tests too; I/O in `core`; a method of `Path`
  that asks the disk outside the files that `PATH_ASKERS` lists; `std::env` outside the command line; a contained
  library outside its owning module (every library of the product has its owners in `xtask/src/owners.rs`, named by the
  bans of `xtask/src/bans.rs`); a dependency `xtask/src/approved.rs` does not list for that crate; tests that use a
  higher layer than the test kit; a crate manifest with any key beyond its name, inherited package fields, shared
  dependencies, features, targets under `src/` and the workspace's lints; a build script, or a configuration file beside
  the gate's own (`clippy.toml`, `rustfmt.toml`, `.cargo/`, `.gitleaksignore` and the like); any setting in
  `.cargo/config.toml` beside the gate's own: its alias, the guard's home, and the one compiler flag by which the mail
  library checks every text it reads (the package step alone adds those that rewrite the builder's paths); a secret
  silenced by its marker.
- **Robustness:** any attribute but `derive`, `must_use`, `inline`, `repr`, `non_exhaustive`, `default`,
  `global_allocator` and the helpers of clap and serde: a `cfg` names `windows` or `unix` (a test may also ask for that
  compiler flag), `#[test]` stands only under `tests/`, `#[expect]` and `unsafe` only in `crates/start/src/launch.rs`; a
  macro defined in the code, `include!` or a glob import; an `extern crate` line; a raw name that is no keyword;
  `cfg_select!` and `thread_local!`; an attribute, an item or an `unsafe` block inside a macro; a macro whose inside no
  check can read; one platform's condition inside another; an assertion in product code; unchecked integer arithmetic;
  and in product code a wait without a deadline or an error turned into nothing, unless `xtask/src/allowed.rs` lists the
  place and why. An error is turned into nothing by `.ok()`, `Err(_)`, an `Ok` in a `let .. else` or in an `if let` or
  `while let` without an else, a closure that ignores its error, a result that is dropped or bound and never looked at,
  and a fallback on a call that returns a result in the workspace; not named, since the text does not tell, are `is_ok`
  and its kin, a fallback after `parse` or `try_from`, and `flatten`. A `send` on a channel and a loop over a receiver
  are waits. Refused too: a public name that only its own code or tests mention; a name that holds `legacy` or `oldest`;
  a static with state inside, also behind a type; standard output and error below a program's edge. A listed place that
  no longer needs its leave is a fault, and so is one whose code changed since its hash was recorded: an entry of
  `xtask/src/allowed.rs`, `xtask/src/unbounded.rs`, `xtask/src/unbounded_above.rs` (a field bounded elsewhere in the
  code, the second for `sync` and what stands above it) or `xtask/src/sized.rs` (one that grows with the input by
  design) carries the hash of the function it names, or of the type with its methods, as the ledger hashes a function.
  To renew an entry, read its reason against the code as it is now, put the hash the fault prints into the entry and run
  `cargo xtask seal`; where the reason no longer holds, mend the code or the reason first. A constant bounds a field
  where the module compares or cuts something with it and a test asserts it. Judged are the collections in every type
  that holds shared state (a lock, a channel, a join handle, a cell, an atomic number) and in what such a type holds,
  the variants of an enum included. A lookup turned into a loop (`get_mut(..).into_iter().for_each(..)`,
  `skip(n).take(1)`): write `let Some(..) = .. else { return };`. A banned path is found under any name that an import,
  a type or another module of the workspace gives it, and inside a macro; a macro is known by the last part of its path.
- **Tests:** more than one test program in a crate (it is `tests/suite/main.rs`); a test without an assertion, or with
  one that holds for many values; a sleep or the real clock (`SystemClock` too, but in the files that `REAL_CLOCK_TESTS`
  of `xtask/src/owners.rs` lists, which drive real programs, disks or threads); a function under two conditions; a home
  set anywhere but through `sift_testkit::homes`; a real machine's path. A helper named `assert_*` that asserts counts
  as an assertion; generated text is compared with a golden file through `sift_testkit::golden::assert_golden`, which
  writes `NAME.new` for review. Each entry point for untrusted input in `xtask/src/surfaces.rs` owes its named property
  test of hostile input, drawn from `sift_testkit::seeded::Seeded` (the gate tool draws from the `Seeded` of its own
  suite, so that it can test itself while the product does not build). Tests run with `SIFT4_HOME` at
  `target/guard-home`, and the `tests` step fails if that folder appears. The three lists of files that are spared a ban
  can only fall: a file that no longer needs its place is a fault.
- **Docs:** a name in backticks in `docs/`, `AGENTS.md` or `README.md` that the code or the repository lacks: a type, a
  name with an underscore, a call, a path of the code or of a file, also inside a span of several words. A name of
  others is written without backticks.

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
deadline, every queue a bound. Arithmetic on what a file or a peer said is checked and refused, never saturated:
saturating is for counts and spans. A limit is met by splitting a function, never by hiding a branch in a chain.
A drop only tidies: a type that can fail to close has a close that returns the error.

Errors carry their cause and are passed on; the text that reaches a person is made at the edge and says, in one
plain sentence, what happened and what to do. Modules hold one responsibility, imports run from the standard
library through foreign crates to the crate's own, and nothing is written twice: a second use moves the logic
into one function that both call. Prefer the simple, explicit form an experienced reader expects over a clever
one, and leave a file more consistent than you found it.

## Working as a sub-agent

- Change only the files your task names; never the gate's files or `proof/`. If a check seems wrong for your
  case, report the case; do not work around it. A place `xtask/src/allowed.rs` should list goes into your report
  with its reason. No new dependency: report the need.
- Never commit, stage, stash, reset, check out or restore, and never run `cargo xtask seal`, `api`, `sign`,
  `adopt`, `prove` or `attest`. Other agents work in the same folder: a file you did not change is not yours.
- Test first where behaviour changes; where it must stay, existing expectations stay unchanged.
- Check narrowly and print only failures: `cargo check -p sift-NAME`, `cargo clippy -p sift-NAME --lib --bins
  --locked`, `cargo xtask gate structure`, `cargo nextest run -p sift-NAME --locked`, `cargo fmt -p sift-NAME`. If
  cargo waits for a lock, another agent is building: wait.
- Fixtures are fictional: invented names, reserved example domains, no path of this machine.
- Report plainly: what changed, the commands run with their last lines, what is unverified or undone, and anything
  that looked wrong beyond your task. A test that fails is reported with its cause found (which line gives which
  value), not as a question.

## Working from the issues

What is left to do is the open issues of the project's repository on GitHub, in the milestones that
`docs/status.md` reports on. An issue's title begins with its id (M2.05); its body gives the goal, where the code lies,
the change, the tests to write first and when it is done, and names the issues it comes after.

- **Order:** take an issue of the earliest milestone whose predecessors are closed. Issues without open
  predecessors run side by side when they touch different crates.
- **Roles:** the session that works an issue is the reviewer of this file: it alone records (`cargo xtask api`,
  `sign`, `seal`, `adopt`, `prove`, `attest`), commits, pushes and merges. It hands an issue, or one part of it,
  to a sub-agent in a worktree on the least model that does it well (the issue says a weak, a medium or a strong
  model), checks what comes back and rewrites what falls short. Sub-agents never commit.
- **Landing:** one branch per issue, named by its id and cut from v4; one pull request into v4 that closes the
  issue and says the scenarios, what changed, the commands run with their last lines and what is unverified.
  The reviewer merges it once the bar has passed on its last commit and it has read the whole diff. Pushing
  directly to v4 is refused; a change to `docs/status.md` rides in the pull request of the issue it reports.
- **Waiting for the owner:** an issue labelled as needing the owner says what it needs (a dependency, a
  download, a copy of data) and waits for the owner's answer in that issue; nothing in it is assumed. A new
  dependency is proposed there with its licence, its last release and who maintains it, unless the issue says
  the owner has decided.
- **What is found on the way** (a defect, a gap, a number that misses its bar) is mended in the pull request at
  hand or becomes a comment on the open issue it belongs to; it becomes an issue of its own only where no open issue
  holds it and it is not mended at once. An issue whose rest lands with another is closed into that one with a
  comment that carries its bar. `docs/status.md` keeps progress and proof, this file the decisions; the issues keep
  what is owed.
- **The machine:** at most four heavy jobs at once (a benchmark, a full gate, a mutation run); look at the load
  before a measurement. Nothing of the owner's machine or data goes into an issue, a pull request or a commit:
  where harnesses and data sets lie is in the reviewer's notes outside the repository.

## Decisions on record

By the owner unless marked otherwise.

- 2026-12-17: remote workers and remote collections stay; no graphical interface.
- 2026-12-19: sift 4 lives in the sift repository on GitHub as the public branch v4, beside sift 3 on its
  default branch. There is no CI for the time being: the gate runs on the developer's machine. CI, also for
  macOS, and the scheduled advisory audit come later.
- 2026-12-19: a finished issue lands by a pull request into v4 that the reviewer merges once the bar has passed
  and it has read the diff. Never into the default branch, no force push, and no tag or release without the
  owner.
- 2026-12-19: a model becomes a package through a packer written in Rust, a command of the model worker's
  program, which writes the graph from the published weights; no Python anywhere. The engine for full speed is
  built by TensorRT's own command-line builder.
- 2026-12-19: PDF files are read by the established C++ library as a pinned binary, loaded at run time by the
  convert worker only; mail is read as `.eml` and `.msg`; the module that starts processes moves, with its one
  `unsafe` block, into a crate of its own below `encode`, so that the engine can start a worker under a memory
  cap.
- 2026-12-19: the gate gets ONNX Runtime 1.32.0, the CPU build, from Microsoft's own release: the archives for
  Windows x64 and Linux x64, pinned by checksum as a tool, unpacked outside the repository and named to the
  tests by the environment variable the binding crate reads.
- 2026-12-17: the licences ISC and Zlib are allowed, and five crates may appear in two versions (`deny.toml`):
  getrandom and r-efi of the tokenizer's and rand's trees, syn of the tokenizer's derive macros, and windows-link
  and windows-sys of tempfile and walkdir.
- 2026-12-18: Rust stays; sift 4 serves the five musts of `docs/README.md`, and what sift 3 held beyond them stays
  out unless a test named in `docs/scope.md` admits it. The model, passages, ranking model and runtime are fixed in
  `docs/evidence.md`; `sift` and `sift-model` stay two programs, shipped together.
- 2026-12-18: no comments in the sources; the lints `missing_errors_doc` and `missing_panics_doc` are off since
  they demand doc comments.
- 2026-12-18: the engine starts on Windows through `windows-sys` and one `unsafe` block in
  `crates/start/src/launch.rs`, as the pinned standard library cannot start a process that inherits no handle;
  `unsafe_code` is denied, and that block alone expects it.
- 2026-12-18: the HTTP door and client run on `hyper` and `tokio`; every JSON shape is a `serde` wire type of
  `sift-serve`, converted to and from the engine's types. The MCP door stays sift's own over typed messages.
- 2026-12-18: crate roots are thin and the order of `mod` lines is the module hierarchy (rustfmt keeps it:
  `reorder_modules = false`).
- 2026-12-18: commits are made along the way; work goes to the least model that does it well (Haiku or Sonnet,
  Opus rarely), the reviewer checks and rewrites what falls short, and sub-agents never commit.
- 2026-12-19: TensorRT is bound through ONNX Runtime and the `ort` crate: its TensorRT provider runs an engine
  kept beside the model's package, and NVIDIA's TensorRT RTX provider serves where no engine lies. No binding of
  sift's own and no `unsafe` for it. The forward passes in `infer` and the tensor library left with #189. A
  mutant that no test can tell from the original is first made visible (a value a test sets, a seam, a crash mode
  of the fakes); only what then remains is listed in `xtask/src/excused.rs`.
- 2026-12-20: every model that may need a GPU (embedding, ranking, reading) is provided by the project as a
  package on Hugging Face, runs through ONNX Runtime and TensorRT and can run on a remote worker. A user packs
  nothing: the one build that is bound to a GPU runs on the user's machine, and the project publishes no engine
  bound to a GPU.
- 2026-12-20: reading a PDF makes the most of the file: its pictures, plots and tables are read by the reading
  model too, while text that a file holds is kept exactly.
- 2026-12-20: one store format until the first release: no reader for an older layout; a store of another
  format is refused with the advice to sync anew.
- 2026-12-20: v4 takes changes only through pull requests: a rule on GitHub requires one, administrators
  included, and refuses force pushes and deletion.
- 2026-12-20: a new crate version enters only when its release is at least seven days old. Approved crates:
  saphyr-parser for front matter; rustls and tokio-rustls for TLS (its provider: 2026-12-22), with trusted roots from the platform's
  store through rustls-native-certs and rcgen in tests; zip and quick-xml for office files; mail-parser and cfb
  for mail; pdfium-render with a pinned PDFium binary of the pdfium-binaries project for PDF; mzstd for text
  frames, with ruzstd as the independent decoder in tests. The licence BSD-3-Clause is allowed for the crates
  subtle and aws-lc-sys alone.
- The reviewer, pending the owner: the lints `redundant_pub_crate` (contradicts `unreachable_pub`),
  `significant_drop_tightening` (proposes changes that do not compile or release a lock too early) and
  `unused_result_ok` (`.ok();` is allowed only where `xtask/src/allowed.rs` lists the place) are off.
- 2026-12-22, proposed by the reviewer: a cell in Excel's machine-dependent date formats (the built-in formats 14
  and 22) is written year-month-day, since what Excel shows there depends on the machine; a number format the
  reader cannot follow shows the plain value instead of refusing the workbook.
- 2026-12-22, proposed by the reviewer: an answer says that a collection is searched in part until its next
  sync, not which file of its store is at fault: an answer goes to agents and to callers on a network, and the
  store's files are the operator's matter. `status`, the listing of collections for the local caller and the
  sync report name the files.
- 2026-12-22: sift reads files with readers of its own and hands none to a library that reads many formats for
  it. The families it serves are PDF, Word, PowerPoint, pictures, Excel, text and notes, archives and mail (#398).
  Pictures are read by default, an archive becomes one document for each file inside, and the reading model is
  sift's own, on ONNX Runtime and TensorRT: no Tesseract.
- 2026-12-22: one configuration file holds sift's settings, for a person to read and edit (#395): a TOML file,
  read by the crate toml and changed by the commands through toml_edit, which keeps a person's comments. A home
  with the older JSON configuration is refused with the advice to add its collections anew.
- 2026-12-22: TLS runs on rustls with the provider aws-lc-rs, since rustls has deprecated ring (#236). Besides zip,
  tar (a reader of sift's own) and gzip (the crate flate2, which zip brings) archives are read; Outlook data files, 7z
  and rar are not, for now (#398). Model packages are uploaded to Hugging Face by the owner from what the reviewer
  prepares (#273). Until ONNX Runtime's release holds the correction for TensorRT, the RTX route is the default on a
  GPU (#277). The reference knowledge base is built after the vector clusters of milestone 5. The remote worker is run
  by hand between two processes of one machine, and a run between two machines stays owed (#280). The Outlook reader
  is checked against public sample files, each download named to the owner first (#409).
- 2026-12-22: an entry of the gate's allowlists carries the hash of its code and lapses when the code changes
  (#386); a timed run does not start beside another run of the repository (#387). A release-time check of
  throughput is not built for now (#388).
- 2026-12-22: the vector clusters keep every cluster's centre in memory, about 29 bytes a row, and a search reads
  the clusters it wants: of the two layouts the experiment left, the one that meets every accuracy bar (#205). The
  owner's word was "lgtm" to the reviewer's recommendation.
- 2026-12-22, proposed by the reviewer: a file that holds others is one document for itself and one for each file
  inside that sift reads, addressed `path#name`; holders nest to a depth of three; a file inside that cannot be
  read is reported alone. A message's field `date` holds the day until a filter compares a date with a time (#406).
  The convert worker loads PDFium from beside its own program, or from the path its first argument names.
- 2026-12-22, evening: no second embedding model is derived beside the serving one: a collection's dimensions are
  cut from the model's vectors, and another model means adding the collection anew (#213). `sift stop` wins over a
  caller that waits for its sync: the caller is told that the engine was stopped and starts none anew (#385). The
  older binary Office formats (doc, xls, ppt, xlsb) and HEIC pictures are not read for the time being (#398). A
  crate the workspace already uses is listed for another crate by the reviewer, who names it in the report; a
  crate new to the workspace still needs the owner's word. A second session may work beside the first on other
  crates: the first briefs it and reads what it lands.
- 2026-12-22, late evening: the audits of the TLS crates are recorded as they can honestly be made (#236, #275): trust
  by publisher for the rustls family and for windows-sys, whose publishers the imported audit sets trust; exemptions,
  named as unaudited, for aws-lc-rs, aws-lc-sys, ring and getrandom 0.2 (ring's tree is not built), schannel,
  security-framework and core-foundation; audits by the reviewer of the small crates. The owner's word was "a" to the
  reviewer's recommendation.
- 2026-12-23: the packages live under the owner's own account on Hugging Face, one repository for each model; the
  reviewer uploads them as private and they become public on the owner's word (#273). No engine prepared for a GPU
  is published beside a package (#277). A new model for fetching by name comes with a new release, whose table
  names the repository's commit; an older release keeps fetching its own commit.
- 2026-12-23: a decoder crate for the double-byte character sets of mail is allowed, with the licence
  BSD-3-Clause for that crate alone, once the reviewer has verified it (#442). No crate for the trusted roots for
  now: what the documentation says of the environment's certificate files holds (#464). The crate untrusted may
  appear in two versions, as `deny.toml` records. The agent tool's local settings file is ignored by git (#466).
  The archive of the PDF library is fetched anew and unpacked whole with its licence folder (#443).
- 2026-12-23: a passage whose vector is no number is left out of meaning and reported, words still find it, and
  a sync stops only when many are (#475). Weights that are no numbers refuse a model at packing (#475).
- 2026-12-23: three lanes on Opus write and land the issues of one area each, beside a lead session that briefs,
  decides and measures; the lanes run no mutation and no attack, which become one pass when the code has settled
  (#195), and several issues may land as one pull request with one run of the bar.
- 2026-12-23, by the reviewer: a value under a merged cell is left out in OpenDocument as in Excel (#467).
- 2026-12-23, afternoon: sift and the libraries it loads send no telemetry: the model worker turns the runtime's
  off before the runtime is loaded, the gate sets the switch for what it starts, and the test kit refuses to open
  the runtime on Linux without it (#492).
- 2026-12-23, afternoon: the user chooses the route a model runs on, and sift downloads in one place only: its
  setup command, a wizard for a person and flags for an agent (#500). Nothing is fetched silently at first use.
  The default offered is the fastest route the machine has: TensorRT on an NVIDIA GPU once ONNX Runtime's release
  holds the correction (#277), NVIDIA's RTX provider as the small option beside it, the CPU always; a slower route
  is named as slower. The libraries a GPU needs come from their publishers (#279). The fast route on a Mac is
  still to be found (#498).
- 2026-12-23, afternoon: a model worker whose engine is gone ends by itself on every platform, without teardown
  and without counting as a crash to the system; no job object of Windows for it (#404). The vector step of a
  search at 28 ms is accepted for the time being (#489).
- 2026-12-23, afternoon: the two packages are public on Hugging Face, and the account's name may stand in the
  table of provided models: the file that holds nothing but that table is the second one the check of private
  words leaves out, beside the licence (#276, #281). The owner's user name is no private word: that check is for
  real data that must never be committed, and whether a public name may stand is the reviewer's judgment when it
  reads the diff. The picture decoders are approved for the convert worker: png,
  zune-jpeg, tiff, gif and image-webp with the crates they bring, each verified by the reviewer first, and a
  reader of sift's own for BMP (#439).
- 2026-12-23, by the reviewer: a text that names no character set is read as UTF-8 if most of its letters are
  sound and as Western otherwise, in every reader (#442, #467). No function is left out of coverage: code that
  ends its own process is shaped so that a test runs every line of it on a child.
- 2026-12-23, afternoon: the packer holds only what the project's models use: a bidirectional model of the
  family qwen3 for embedding and one of the family modernbert for ranking, each pooled by the mean. The writer
  for BERT and RoBERTa, the other poolings, the causal path and the quantizing step are gone, and such a model is
  refused with its reason; the reading model's family joins when it is chosen (#513). Every crate is reviewed
  before its mutation run, and mutants start only where nothing major came up.
- 2026-12-23, late afternoon: the picture decoders and the crates they bring are audited, not exempted and not
  trusted by publisher (the owner: read them with agents): readers on the small models read every file of png, gif,
  weezl, tiff, fax, image-webp, byteorder-lite, quick-error, zune-jpeg and zune-core, and the reviewer the unsafe
  code and their claims (#439). By the reviewer: half stays at the version an imported audit covers; miniz_oxide
  may appear in two versions, since png and flate2 ask for different ones; zune-jpeg stays at 0.5.15, whose
  options sift sets before the headers are read, until macOS is built.
- 2026-12-23, evening, by the reviewer: a picture that a mail shows inside its text is a document of its own only from
  200 pixels on each side, so that a pasted screenshot is read and a logo costs the reading model no page; an attached
  picture always is one (#552).
- 2026-12-23, evening: TensorRT is an option of the setup command and its default; before anything of it is fetched,
  setup shows one line that says what TensorRT's licence lets the software collect, with the licence's address
  (#562). By the reviewer, from a run on the GPU: the default holds where the engine fits the GPU's memory (#566),
  and the TensorRT route's libraries are ten files, on the worker's search path (#561).
- 2026-12-23, evening: zune-jpeg stays at 0.5.15, the release that was audited, until the first build for ARM: the
  fault in its ARM kernel is out of reach on the platforms that are built (#567).
- 2026-12-23, night: reading by a model is cut into the issues that need no model (#573, #585 to #588) and those
  that wait for its choice (#222, #224, #282, #283). A page's hidden text of an earlier recognition is ignored and the
  page is read anew; the hidden text serves where no model is set or the reading fails. On a page that holds text and
  pictures the file's text is kept and the picture regions are read, the whole page only where it is mostly a
  picture. A new reading model reads no page again. The bar is ten pages a second on the reference GPU. The reader is
  a fast pipeline of small networks for every page with a small vision-language model for charts, figures and hard
  pages, or one model if a single one reaches the bar; its weights carry a permissive licence, unless a restricted
  one is the only good option. Pictures inside Word, PowerPoint and OpenDocument files are read like a mail's (#282).
- 2026-12-23, night: the link between an engine and a model worker on another machine runs under TLS, and no plain
  option stays (#280). The device setting names the route that runs, and setup writes it from what the machine has:
  there is no automatic value. A route that does not load steps down to the next slower one, and the engine says so
  with its reason; sift fits whatever GPU it finds by measuring from small shapes to large (#566).
- 2026-12-23, night: the libraries of a GPU are fetched from their publishers, pinned: sift ships none and hosts no
  copy. TensorRT becomes the one GPU route and the default with the first release of ONNX Runtime that holds the
  correction; the RTX route serves until then and is dropped after; no nightly build is pinned (#277). The model
  worker is not sandboxed for now; when pins change, the reviewer looks at the fetched libraries for network
  libraries and watches one run for outside connections.
- 2026-12-23, night: the setup command is the primary setup and nothing else (#562): a header and two lines of
  intro; where sift keeps its data; the GPU or the processor, each with what it needs, and that choice is the yes;
  the downloads side by side with their progress; on a GPU the model prepared in view; done, with what is set and
  the next commands. A user gets the models sift provides: setup asks for none. No licence is listed or accepted in
  setup; the documentation holds one table of everything setup fetches, with publisher, version, licence and page.
  Setup adds no folder and starts no sync.
- 2026-12-23, night, by the reviewer: the ten patiences a file that holds others gets are the length of a turn, not
  a verdict: after them it gives the convert worker back and goes on behind its place in the same sync, and it ends
  early only for a reason of its own (#577).
- 2026-12-23, night: the reference knowledge base is built last; until then scaling is measured at four sizes and
  extrapolated (#584). The mail library's checked reading is on, as the one compiler flag of the workspace (#442).
  The guard refuses a sub-agent's writes outside the repository and its scratch folder (#583). The step of the bar
  that refuses a commit while proof is owed comes after the pass of proof and attack (#180, #195). The list of issues
  is kept short: closing comes before finding, as the section on working from the issues says.
- 2026-12-23, night: before its mutation run a crate is read whole by single readers on the small models, again
  and again until a read brings no major finding; then by a panel of readers, each from another side, three for a
  small crate and up to eight for the largest; only when the panel too finds nothing major do the mutants start.
  Readers also follow flows across crates. Every finding is listed and the reviewer judges; what the reads find is
  one issue with a list a crate (#599). Measurements stay as small as decides the question: the ten million are
  not embedded anew for a change of code.
- 2026-12-24: after a second screen the embedding model and the ranking model stay as chosen. Three reading
  candidates go on to the speed run on the GPU: a small pipeline for every page, and two readers for tables,
  charts, figures and hard pages; `docs/evidence.md` names them (#221).
- 2026-12-24: a test of function has a time limit for safety only. A slow test is said by the bar and fails
  nothing, and the list of slow tests is read at a release; the limit against hangs is to follow the machine's
  speed, so that tests pass on other hardware and beside other work (#538).
- 2026-12-24: where the models run is the first question of the setup: this machine's GPU, its processor, or a
  worker on another machine. `sift-model` keeps its command `fetch`, so that a person can set sift up anew later
  (#280, #562).
- 2026-12-24: the fusion's rule stays as it is: where 200 or more passages match the words with one score, the
  words give them no edge over a passage that meaning alone found. A table of a web page stays a table where it
  has header cells; one whose cells hold headings, lists or several paragraphs, or that has one column, gives
  blocks.
- 2026-12-24: the local settings of the main checkout run the guard from the sealed copy in the git folder. Two
  lanes go on beside the lead, which writes more of the code itself.
- 2026-12-24, by the reviewer: a change of how words are cut or folded raises the index's rules number, so that
  the next sync derives every part anew, and not the store's format.
- 2026-12-24, evening: one engine serves a GPU, chosen by the memory that is free from a ladder of 4, 8, 16, 32
  and 64 rows by 4,096 tokens; a text is cut at 4,096 tokens for embedding. A user's machine searches nothing:
  the project measures the table (`docs/evidence.md`). The sizing comes in five steps: the ladder in the
  engine's build; the rung by free memory, each built engine measured and built once more if it came out slow; a
  command to calibrate; a check at every reload that steps down; one account of GPU memory across the models
  (#566).
- 2026-12-25, by the reviewer: an engine says its size in a record beside it and lies in a folder named by that
  size; one without its record is refused. Where engines of several rungs lie side by side a worker takes the one
  built last, until the choice by free memory is built. The ranking model has two rungs: 20 pairs, one phrasing,
  and 100, a whole call. Since two clean builds of an engine agree within 2%, none is built a second time for
  speed (#566).
- 2026-12-25: the reading model describes every picture of a document, and no setting turns that off. The largest
  embedding engine is 32 rows: it is as fast as one of 64 and holds 3.6 GB less. By the reviewer: an engine built
  without a size is that one, and for the ranking model the one of 20 pairs. The reader's decoder is written by
  the packer in a form of sift's own, whose measurements are in `docs/evidence.md` (#221, #222, #566).
- 2026-12-25, by the reviewer: a reading model is one folder that holds its packages side by side, one of each kind
  it needs (`reading` and `layout` at first; the kinds of today stand below). A user names that folder, sift finds
  the parts by the kind each package states, and a folder that lacks a part or holds two of a kind is refused with
  what is amiss. A kind sift does not know is passed over, so that a folder with a later part serves an older sift
  (#283).
- 2026-12-25: on a page that a model read, printed page numbers are left out; headers and footers are kept, placed
  first and last on the page; within one document a header or footer that says the same as on the page before is
  dropped. By the reviewer: this holds only for what a model read, a page that holds text keeps every word of the
  file; "the same" means the same words, so a header with a date or a number that changes stays; the worker marks
  the headers and footers in the page's text by two control signs (#282).
- 2026-12-25, evening: pictures are described by LightOnOCR-3-1B, which the owner chose over its smaller sibling.
  By the reviewer: a reading model's folder holds four kinds of package today: `layout` (the regions of a page),
  `lines` (two small networks that read text line by line), `reading` (tables, charts and formulas, many side by
  side) and `describing` (pictures); what the describing model writes stands in a page by one rule, as words,
  rows of cells and `![what a picture shows]()`. A load proves each of them against a reference it carries, the
  reading and the describing model twice, the second time seated beside the first at work (#222, #282, #283).
- 2026-12-25, evening: the ten seconds a test has stay as they are; no limit is raised to make a bar pass. While
  several sessions write at once, one of them runs every bar: the others check narrowly, measure the lines of
  what they changed and hand over a patch with its commit text, and the pieces that are ready land together with
  one run of the bar.
- 2026-12-25, evening, by the reviewer: the models of one engine share one account of the GPU's memory: a worker
  is told at its start what to leave free for the models that are set and not loaded yet. An engine and a
  reading worker on two machines each take the other for gone after thirty seconds of silence, and a worker that
  runs other packages than the engine's folder holds is refused, since a page is not read again (#566, #283).
- 2026-12-26, by the reviewer, from runs on the GPU: the reading model's engines seat 16 regions side by side, the
  recogniser reads lines in runs of 16, not 64 each, and the describing model seats 2 pictures, not 4: with the
  larger sizes the reading folder alone filled a card of 24 GB, and a page with a table and pictures failed for
  want of memory. `sift reader` measures what the two large models hold, so that the other models leave them
  their room. Larger sets come with the choice by free memory (#566).
- 2026-12-26: the gate is finished and closed before any other crate is gone over as thoroughly, since their proof
  rests on it: its open issues are worked at once, and five readers went over it from five sides (#698). The reviewer
  uploads the reading packages to Hugging Face itself once the models are fixed; while they still change, nothing is
  uploaded (#283).
- 2026-12-26: the advisory checks for unsound and for unmaintained crates hold for every crate, and paste
  (unmaintained, needed by the tokenizer, no patched version) is the one listed exception. One more compiler setting
  is allowed: the one that rewrites the builder's paths in shipped programs. A sub-agent may read with `gh` and do
  nothing else with it. The bar refuses while something is staged and other changes lie in the tree, so that what is
  tested is what is committed. The guard's hook names every tool that runs a command. Each of these holds from the
  pull request that builds it (#698).
- 2026-12-26, by the reviewer: an exemption of a dependency needs a note that says what was read; the large crates
  of C and assembly stay exempted on those terms (#407). The Linux step keeps a build folder for each checkout, and
  the parcel of a Unix system lies apart from the one of Windows.
- 2026-12-26, later: nine rows of the ledger whose mark did not rest on a mutant that ran are owed again (#698).
  What is built on Windows or Linux and can be read is read, and C and assembly stay unread on trust in their makers
  (#407). A fault found in another project's crate is reported to its makers once the reviewer has reproduced it and
  the owner has seen the text. For the lanes' questions the reviewer decides as the owner would, records it, and puts
  before him only what it is unsure of or what is his alone.
- 2026-12-26, by the reviewer on that word: a proof does not lapse when its tests change, since every changed test is
  signed by the reviewer; when a run of the gate is killed, the next run waits for what it started, with no job
  object and no crate for it (#465); the gate tool depends on no crate of the product, the test kit included, so that
  it can test itself while the product does not build; two places are owners of the ban on a deadline that never
  comes, the turn of a collection's own work and a worker's call without a budget, which is how the engine sends bulk
  work.
- 2026-12-26, later still: the guard is called for every tool, and a call is refused where the guard cannot answer; a
  sub-agent may use only the tools the guard knows. The package step may hand Microsoft's compiler the flag that
  rewrites the builder's paths in C code, for its installs alone: Microsoft does not document it, and the scan of the
  parcel is the judge. A crate whose audit says that it was not read is read, or exempted only where no platform that
  is built builds it. The released programs need Microsoft's C runtime, and no flag links it in for now: the
  documentation of the setup is to name it (#501). Each of the two files that the check of private words spares is
  spared for its one word alone, and a push is read by a hook before it leaves.
- 2026-12-26, by the reviewer, when the check of sizes was widened to every type that holds shared state: four
  fields that nothing bounded are bounded now (a search attempt keeps one failure for each damaged file; at most 64
  names are looked up at once by one dialer, and a further one is refused; every page on the reading tray has a least
  weight, and at most 1,024 pages gather at the desk), and what one listing step hands on stays unbounded until its
  cut has been measured (#599). `Box<dyn Error>`, the real clock in tests and the methods of `Path` that ask the disk
  are refused outside the files that use them today, and those lists only fall.
- 2026-12-26, at the end of the sweep: a function's hash holds the blanks inside its strings too, and the rows of the
  ledger that lapse by that are owed again (#466). The scan of a packed program looks for a private word as a whole
  word of readable text, since a short entry of the list matched by chance where two names lie end to end; the
  owner's list and the rule for sources, documents and commits stay as they are.
- Not checked at the moment: macOS; will be added later to GitHub CI.
