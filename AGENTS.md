# sift 4

The engine of sift 4: a store of immutable segments under manifests, one pool that balances the stages of a sync, one
agent that holds the models for every engine of a user, search by exact words and by meaning, and a command line, an
HTTP and an MCP door over them. Its concept is
[docs/README.md](docs/README.md): what it must do, the design, the evidence and the order of work.
[docs/store.md](docs/store.md) names every file a store holds, its owner and when it is deleted.

## Layout

Crates are layers, each using only those before it: `core` (no I/O), `plan` (the planner of the models, no I/O: which
model lies on which device and when it leaves, the ledger of a device's memory, the sizes of calls, what counts as
hung), `store`, `index`, `sched`, `proto` (the messages between engine, agent, model worker and convert worker), `start`
(process start, memory cap), `tls` (certificates: whom a connection trusts and what a door shows), `reach` (the outgoing
connection: an address reached under one deadline, one bounded HTTP exchange), `convert` (the convert worker: a file in,
its documents out; the only user of the libraries for zip, mail and PDF), `model` (model folder, tokenizer, what a model
costs on a device), `fetch` (a provided package by its name, over HTTPS, checked and resumable), `infer` (the session
runtime, the packer, the `sift-model` program, which without a command is a model worker; the only user of `ort`),
`encode` (the engine's side of the agents: the links and the seam a sync or a search calls a model through), `agent`
(one agent a user and machine: it starts the model workers, holds the models as the planner says and serves every engine
of that user), `sync`, `search`, `engine` (home, collections, background syncs, the models an engine uses, remote
engines), `serve` (the doors: HTTP, MCP, their JSON, the client; and how an engine finds, starts and ends the agent,
with the shelf that fetches a model's files), `cli`. `testkit` holds the fakes and the reference scorer that tests
share. A model runs through ONNX Runtime 1.32.0 (`session.rs` holds that seam) on the CPU, CUDA,
TensorRT or the RTX provider; the gate builds and tests the CPU form. `sift-model pack` builds a package from a
published model, and `sift-model engine` its TensorRT engine.

## Gate

`cargo xtask gate [STEP ...]` runs its steps, or those named, and fails if one fails: `format`, `sealed`, `tools`,
`lint`, `structure`, `layout`, `advisories`, `dependencies`, `features`, `vet`, `unused`, `secrets`, `history`,
`private`, `tests`, `linux`, `mutants`, `attack`, `package`, `packaged`. It needs the toolchain of
`rust-toolchain.toml`, the tools pinned in `xtask/src/tools.rs`, and two libraries: ONNX Runtime 1.32.0 named by
`ORT_DYLIB_PATH` and PDFium 8179 named by `PDFIUM_DYLIB_PATH` (on Windows also `ORT_DYLIB_PATH_LINUX` and
`PDFIUM_DYLIB_PATH_LINUX`, the Linux libraries as WSL sees them); the `tools` step says where to get them. Each fault
names its fix, and what a step checks is its code: `xtask/src/steps.rs` lists the steps, and the tables beside it
(`bans.rs`, `owners.rs`, `approved.rs`, `allowed.rs` and the like) say what is allowed where. This section holds only
what a person has to know to work with the gate.

- **The bar.** `cargo xtask bar` runs the cheap steps, the ratchet (every package of `RATCHET` in `xtask/src/ratchet.rs`
  held to structure, lint and full coverage, and every test of a crate under `crates/` signed; the gate tool's own tests
  are held by the seal), the check that the guard is placed and called, and the checks of what is staged. These three
  only the bar has: a tree is whole when the bar passed on it, not the gate alone. The hooks run it (`git config
  core.hooksPath hooks`). A tree that passed is stamped in the git folder of its checkout, for the gate tool that judged
  it, and on a stamped tree only the steps that look beyond the tree run again. While something is staged, the working
  tree has to be what the commit will hold: no tracked file that differs from the index and no untracked file that the
  tree's own `.gitignore` does not name. The bar is started through `cargo xtask`, so that it is as new as its sources.
- **A push** goes through `hooks/pre-push`, which asks the address pushed to what it holds and reads the commits it
  lacks, with their messages, the names of their files and who made them, a tag's text with the tags behind it, and the
  name pushed to, for private words; what a commit adds, its message and a tag's text also for machine paths and
  secrets. An address that does not answer refuses the push; so does a branch that moved on at the address since it was
  last fetched, where something would leave: fetch first. A name whose tip is no commit and a commit with more than two
  parents are refused, since no scan reads what they hold. A tip that the address lacks leaves only from a clean
  checkout whose tree passed the bar. A first push of the whole history to a new place is read whole, by today's rules.
- **Private words.** `private` refuses a word of `.git/info/private`, the owner's list outside the repository, and a
  path of a machine (a folder on a drive or in a home), but in the files `xtask/src/machines.rs` lists, whose paths are
  made up and which the reviewer reads. The list is the owner's alone: an agent never prints or edits it and names a hit
  by its number. An entry is found across line ends and runs of blanks and through the unseen letters that copying
  brings along (soft hyphens, zero-width letters, direction marks, variation selectors: the table in
  `xtask/src/texts.rs`); another unseen letter, a letter composed otherwise or one taken from another script hides it. A
  file that begins with the mark of UTF-16 or UTF-32 and reads whole as such text is refused in the tree, as staged and
  in a push, since the scan for secrets cannot read it.
- **Linux.** `linux` repeats lint, tests, `package` and `packaged` in WSL and runs the mutants of the functions that
  only Linux builds. It runs from the main checkout, since git inside WSL cannot follow a worktree that Windows made.
- **Turns.** A run that builds or tests, and the commands `prove` and `mutants`, take the turn of the repository, which
  every worktree shares: a later run says whom it waits for and waits in line, up to forty minutes for each run before
  it. When a run was killed, the next one waits until what it started has ended.
- **Tests.** The `tests` step judges lines only when every test passed, and a line counts as run once one process ran
  it, on each system for itself. Tests run with `SIFT4_HOME` at `target/guard-home`. A test that starts `sift-model` or
  `sift-convert` finds it beside the test program or by `SIFT_TEST_MODEL` and `SIFT_TEST_CONVERT`: no test starts a
  build. A test waits for the threads it starts, since a process that ends inside a call can lose the proof of a line. A
  slow test is said and fails nothing; the limit of ten seconds is against hangs and is not raised to make a bar pass.
- **Advisories.** `advisories` asks the crate index and fetches the advisory database; `dependencies` checks against the
  local copies and fails once they are older than seven days.

Proof is owed per function: `proof/ledger/<crate>.txt` holds each function's hash when its mutants were last all caught
and when it was last attacked, and a new or changed function is owed. `mutants` runs the mutants of the owed functions
and records those whose mutants were all caught; `attack` fails until the reviewer attests (`cargo xtask attest PACKAGE
BY COMMIT`, for the package as it stood when it was attacked). A function's two marks share one line of its ledger: the
marks of a proof run land first, and the commit that is attacked holds them. A hash marked `~` is debt from when the
crate was adopted (`cargo xtask adopt PACKAGE`, for a new crate alone: a package whose ledger git's history holds, or
which the log of attests names, is refused and its ledger restored from git); `cargo xtask prove PACKAGE` mutates what
one package owes, and `cargo xtask debt` shows what is left. A run mutates in parts and records each as it ends, and its
tree rests until the run is over: an edit voids the part at hand, so survivors are mended in another checkout. A mutant
that no test can tell from the original is first made visible (a value a test sets, a seam, a crash mode of the fakes);
only what then remains is listed in `xtask/src/excused.rs` with the reason why no input can tell the two apart. That a
test would be large, slow or dependent on scheduling is no reason.

The gate guards itself. Its files (`SEALED` in `xtask/src/seal.rs`) are sealed in `proof/seal`; each crate's public
interface is recorded in `proof/api/<crate>.txt`, its tests with their helpers and golden files in
`proof/expectations/<crate>.txt`. Only the reviewer changes them and records them again (`cargo xtask seal`, `api`,
`sign`), saying why in the commit. A place that needs a leave (a wait without a deadline, a swallowed error, a field
without a bound) stands in `xtask/src/allowed.rs`, `xtask/src/unbounded.rs`, `xtask/src/unbounded_above.rs` or
`xtask/src/sized.rs` (for the planner, the models, the worker, the links and the agent in `xtask/src/allowed_models.rs`
and `xtask/src/unbounded_models.rs`, for the worker protocol in `xtask/src/unbounded_talks.rs`) with its reason and the
hash of the code that the reason rests on, and lapses when that code changes. To renew an entry, read its reason against
the code as it is now, mend the code or the reason where it no longer holds, put in the hash the fault prints and run
`cargo xtask seal`. In a reason a function is written with its brackets or in backticks and a constant in capitals, so
that the entry follows them.

The guard holds sub-agents to this. `.claude/settings.local.json` runs it before and after every tool call, from the
copy that `cargo xtask seal` places in the git folder from the main checkout, and a call is refused where the guard
cannot answer. The main session passes, and what its calls change is recorded as the reviewer's own. Before a
sub-agent's call the guard refuses only what it can tell exactly: a tool it does not know (`READERS`, `DOERS` and
`WRITERS` in `xtask/src/guard.rs`); a write or an edit whose path is a file of the gate, lies in `proof/` or `.git/`, or
lies outside the trees of the repository and the scratch folder of its session; a git or `gh` command but the reading
ones; a command of the reviewer; and a command line it cannot read to its end. After the call it compares the gate's
files in every tree, and those in the git folder, with what they were before it; among the latter are the files by which
git knows where the main checkout stands (HEAD, the configuration of a worktree, grafts, the shallow file). Whatever the
command was, a sub-agent's call during which one of them changed is told so, the reviewer is told at its next call, and
that agent's further calls that write or run are refused until the reviewer deletes the file that holds it. Where the
guard cannot look after a sub-agent's call (a file held open, its records busy, its note of the call gone), the agent is
told and not held, and the reviewer is told at its next call to run `cargo xtask gate sealed`. A file over 32 MiB is
judged by its size and its time alone. The guard finds a change and does not undo it: the reviewer restores the file.
Until then the seal keeps the bar red for the files it holds; a change of the ledger, of the log of attests or of the
git folder shows only in what the guard tells and in the diff.

Beyond the guard are a change that keeps a file's size and its time, what a program writes after the call that started
it has ended, a call that was cut off, a branch that a write to its file moves and an index that is removed, what a
sub-agent removes in a worktree under `.claude/worktrees/` that it does not stand in, and what leaves the machine, which
is why that stays refused by name. Calls that run at once are not told apart: two sub-agents can both be held for what
one of them changed; a sub-agent can be held for what a command of the reviewer changed that ran on for more than the
two seconds the guard waits or that wrote in that sub-agent's own worktree, for what the Linux gate recorded from inside
WSL, and for what was changed outside every tool call (the owner's editor or terminal, a program that writes the git
folder's configuration by itself); and what a sub-agent changes while a shell command of the reviewer runs, in the main
checkout, in a worktree made by hand or in one under `.claude/worktrees/` that it does not stand in, is taken for the
reviewer's own, so that only the seal and the reviewer's reading of the diff show it. The app copies the settings file
into each worktree it makes: a session started in a worktree made by hand has no guard. If the guard's program is ever
gone, every call of every session is refused: take the `hooks` block out of the settings file in an editor, run `cargo
xtask seal` in a terminal and put the block back. A worktree under `.claude/worktrees/` is a sub-agent's own, but for
the gate's files in it.

The gate owns these files. In the git folder that every worktree shares: `sift-turn/` (its `lock` is the turn; `line-1`
to `line-15`, the places behind it, and `started` are empty and stay; `holder` is written when a run takes the turn and
removed when the run ends in order, and a killed run leaves it for the next to overwrite); `sift-guard/` (the placed
guard, the record of what it was built from, and `xtask.writing`, which a seal that was cut short leaves; and what the
guard keeps: under `calls/` a note for each call that runs, removed when the call ends or once it is a day old;
`reviewed`, the files the reviewer changed last; `faults`, what the calls of sub-agents changed, of which the oldest
that were told go first and what was not told yet is told at least by its number; under `held/` a file for each held
agent, which stays until the reviewer deletes it; under `unlooked/` a file for each look that failed after a call and
for each change that `faults` could not take, which goes once the reviewer is told, at most fifty of them a call;
`hashes`, written anew when a file of the gate changed; and `lock`, which is empty and stays); and
`sift-advisories/fetched` (when the advisories were last fetched; it stays). In each checkout's
own git folder: `sift-stamp` (the tree that last passed the bar there and the gate tool that judged it) and for each
scan for secrets a file whose name begins with `sift-scanned` (what a push or a commit message hands it; removed when
the scan ends, and a later scan clears those older than an hour). In the tree: `proof/attacks.txt`, the log of the
attests, which stays. Under `target/`: `vet-store` (made anew by each `vet`), `package.record` (`package-unix.record` on
Linux; written when `package` passes and anew by the next), `recording.lock` (held while a recording command or a proof
run writes), `guard-home` (the tests' home, which must never appear), and what the tools leave and the next run writes
anew: `package` (`package-unix`), `mutants.out`, `llvm-cov-report.txt`, `llvm-cov-target/`, whose `splits/` the judging
of lines makes anew, and the tests' times under `nextest/`. Inside WSL each checkout has a build folder of its own under
`~/.cache`, which stays. The copy that `packaged` tries, and the folder in which a mutation run keeps its tool's copies
of the tree, lie in the system's temporary folder, each named by its checkout, and go when the step or the run ends; the
next run clears what a killed one left.

## What the gate refuses

Each fault names its fix. This is what to know before writing:

- **Size and shape:** a module over 400 lines (a line counts once for each 120 letters), a type over 10 methods, a
  function over 50 lines, 5 parameters, 10 paths or nesting 4; any comment, doc comments included; a tuple in a
  signature, a field or a type name; an error returned as text or as a boxed `dyn Error` (each crate has its error
  type); a type or constant name defined twice; a function that repeats another but for its names, and logic written
  twice. Tests are spared the ten paths, tuples and text errors, names defined twice, repeats, and the order of modules.
- **Architecture:** a crate using a later one; a crate root that holds more than `mod` and `use` lines (a program's also
  `fn main` and its allocator); a module using one declared after it; I/O in `core`; `std::env`, `std::fs`,
  `std::thread`, `std::process`, the clock and each library outside the modules that own them (`xtask/src/owners.rs`,
  `xtask/src/bans.rs`); a dependency that `xtask/src/approved.rs` does not list for the crate; a crate manifest with
  more than its name, what it takes from the workspace (version, edition, licence and lints), its shared dependencies,
  its targets and its features; a build script or a configuration file beside the gate's own.
- **Robustness:** any attribute but `derive`, `must_use`, `inline`, `repr`, `non_exhaustive`, `default`,
  `global_allocator` and the helpers of clap and serde, which hold names and plain values and no code; a `cfg` that
  names anything but `windows` or `unix`, or one inside another; `unsafe` and `#[expect]` outside
  `crates/start/src/launch.rs`; a macro defined in the code, `include!` or a glob import; an assertion in product code;
  unchecked integer arithmetic and `as`; a wait without a deadline and an error turned into nothing, unless
  `xtask/src/allowed.rs` lists the place; a collection in a type that holds shared state, unless one comparison or one
  cut ties it to a constant that a test asserts; a channel without a capacity; a static with state inside; standard
  output and error below a program's edge; a public name that only its own code or tests mention.
- **Tests:** more than one test program in a crate (it is `tests/suite/main.rs`); `#[test]` outside `tests/`; a test
  without an assertion, or with one that holds for many values (a bare `is_ok` or `is_some`, `!x.is_empty()`, a
  `matches!` that takes any value); a sleep or the real clock; a home set anywhere but through `sift_testkit::homes`; a
  real machine's path. A helper asserts for a test only under a name that begins with `assert_`. Generated text is to be
  compared with a golden file through `sift_testkit::golden::assert_golden`, which writes `NAME.new` for review. Each
  entry point for untrusted input in `xtask/src/surfaces.rs` owes its property test of hostile input, drawn from
  `sift_testkit::seeded::Seeded`.
- **Docs:** a name in backticks in `docs/`, `AGENTS.md` or `README.md` that the code or the repository lacks (judged are
  a type, a name with an underscore, a call, a path of the code and a path of a file; a plain word passes); a file under
  `docs/` that no chain of links from `docs/README.md`, `README.md` or `AGENTS.md` reaches. A name of others is written
  without backticks.

The text does not tell everything. A result behind a name that a function that cannot fail bears too (for the verbs that
end something, as `close` and `stop`, one failing definition makes every use count), a result put under a name before it
falls back, an error taken by its type alone, a fallback after `parse` or `try_from`, `is_ok` and its kin, `flatten`,
and a wait or a loss under a spelling the checks do not know pass unnamed; a field counts as bounded where its
comparison is about one element; two functions that differ by a blank between two words share a hash; a noun is not told
from a verb, and a method of `Path` that asks the disk is known by its name on any type. Integer arithmetic through
`sum`, `product`, `pow`, `abs` and the methods of the operator traits is not told from checked arithmetic; a capacity or
a deadline that is the largest value of its type counts as one; a result handed to a function that drops it, a channel
made through a function value and a collection behind a type parameter pass; public functions that only call each other
are not unused; and an assertion that stands inside a branch, or compares a call with itself, counts as an assertion.
The reviewer reads for these.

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
helpers, never `as`; time comes from an injected clock, every wait has a deadline, every queue a bound. Arithmetic on
what a file or a peer said is checked and refused, never saturated: saturating is for counts and spans. A limit is met
by splitting a function, never by hiding a branch in a chain. A drop only tidies: a type that can fail to close has a
close that returns the error.

Errors carry their cause and are passed on; the text that reaches a person is made at the edge and says, in one plain
sentence, what happened and what to do. Modules hold one responsibility, imports run from the standard library through
foreign crates to the crate's own, and nothing is written twice: a second use moves the logic into one function that
both call. Prefer the simple, explicit form an experienced reader expects over a clever one, and leave a file more
consistent than you found it.

## Working as a sub-agent

- Change only the files your task names; never the gate's files or `proof/`. If a check seems wrong for your case,
  report the case; do not work around it. A place `xtask/src/allowed.rs` should list goes into your report with its
  reason. No new dependency: report the need.
- Never commit, stage, stash, reset, check out or restore, and never run `cargo xtask seal`, `api`, `sign`, `adopt`,
  `prove` or `attest`, nor `cargo xtask gate` without a step or with the steps `mutants` or `linux`, which write the
  ledger. Other agents work in the same folder: a file you did not change is not yours.
- Test first where behaviour changes; where it must stay, existing expectations stay unchanged.
- Check narrowly and print only failures: `cargo check -p sift-NAME`, `cargo clippy -p sift-NAME --lib --bins --locked`,
  `cargo xtask gate structure`, `cargo nextest run -p sift-NAME --locked`, `cargo fmt -p sift-NAME`. If cargo waits for
  a lock, another agent is building: wait.
- Fixtures are fictional: invented names, reserved example domains, no path of this machine.
- Report plainly: what changed, the commands run with their last lines, what is unverified or undone, and anything that
  looked wrong beyond your task. A test that fails is reported with its cause found (which line gives which value), not
  as a question.

## Working from the issues

What is left to do is the open issues of the project's repository on GitHub, in the milestones that `docs/status.md`
reports on. An issue's title begins with its id (M2.05); its body gives the goal, where the code lies, the change, the
tests to write first and when it is done, and names the issues it comes after.
- **Order:** take an issue of the earliest milestone whose predecessors are closed. Issues without open predecessors run
  side by side when they touch different crates.
- **Roles:** the session that works an issue is the reviewer of this file: it alone records (`cargo xtask api`, `sign`,
  `seal`, `adopt`, `prove`, `attest`), commits, pushes and merges. It hands an issue, or one part of it, to a sub-agent
  in a worktree on the least model that does it well (the issue says a weak, a medium or a strong model), checks what
  comes back and rewrites what falls short. Sub-agents never commit.
- **Landing:** one branch per issue, named by its id and cut from v4; one pull request into v4 that closes the issue and
  says the scenarios, what changed, the commands run with their last lines and what is unverified. The reviewer merges
  it once the bar has passed on its last commit and it has read the whole diff. Pushing directly to v4 is refused; a
  change to `docs/status.md` rides in the pull request of the issue it reports.
- **Waiting for the owner:** an issue labelled as needing the owner says what it needs (a dependency, a download, a copy
  of data) and waits for the owner's answer in that issue; nothing in it is assumed. A new dependency is proposed there
  with its licence, its last release and who maintains it, unless the issue says the owner has decided.
- **What is found on the way** (a defect, a gap, a number that misses its bar) is mended in the pull request at hand or
  becomes a comment on the open issue it belongs to; it becomes an issue of its own only where no open issue holds it
  and it is not mended at once. An issue whose rest lands with another is closed into that one with a comment that
  carries its bar. `docs/status.md` keeps progress and proof, this file the decisions; the issues keep what is owed.
- **The machine:** at most four heavy jobs at once (a benchmark, a full gate, a mutation run); look at the load before a
  measurement. Nothing of the owner's machine or data goes into an issue, a pull request or a commit: where harnesses
  and data sets lie is in the reviewer's notes outside the repository.

## Decisions on record

Those that no code holds, by the owner unless marked. What was decided and built is in the code, `docs/evidence.md` and
`docs/scope.md`; what is owed is in the issues; the list as it stood before 2026-12-26 is in this file's history.

- **Scope:** sift 4 serves the five musts of `docs/README.md`, and what sift 3 held beyond them stays out unless a test
  named in `docs/scope.md` admits it. Remote agents and remote collections stay; no graphical interface; no Python
  anywhere. sift reads files with readers of its own and hands none to a library that reads many formats for it; the
  older binary Office formats, HEIC pictures, Outlook data files, 7z and rar are not read for the time being (#398).
- **Where it lives:** the public branch v4 of the sift repository on GitHub, beside sift 3 on its default branch. v4
  takes changes only through pull requests; never into the default branch, no force push, and no tag or release without
  the owner.
- **No CI for the time being:** the gate runs on the developer's machine. CI, also for macOS, and the scheduled advisory
  audit come later; macOS is not checked at the moment.
- **One store format until the first release:** no reader for an older layout; a store of another format, and a home
  with the older JSON configuration, are refused with the advice to begin anew.
- **Dependencies:** a crate new to the workspace needs the owner's word, proposed with its licence, its last release and
  who maintains it; a crate the workspace already uses is listed for another crate by the reviewer, who names it in the
  report. A release enters when it is seven days old. A crate without an imported audit is read, by readers on the small
  models and checked by the reviewer, neither exempted nor trusted by its publisher; C and assembly stay unread on trust
  in their makers, exempted with a note that says what was read. A fault found in another project's crate is reported to
  its makers once the reviewer has reproduced it and the owner has seen the text.
- **Proof comes in one pass:** mutation and attack run when the code has settled (#195), and the step of the bar that
  refuses a commit while proof is owed comes after that pass (#180). Before its mutation run a crate is read whole by
  single readers on the small models, again and again until a read brings no major finding, then by a panel of three to
  eight readers, each from another side; every finding is listed and the reviewer judges (#599).
- **Not built for now:** a release-time check of throughput (#388); a sandbox for the model worker (when pins change,
  the reviewer looks at the fetched libraries for network libraries and watches one run for outside connections); a flag
  that links Microsoft's C runtime into the released programs, which the documentation of the setup is to name (#501).
- **Lints that are off:** `missing_errors_doc` and `missing_panics_doc`, since the sources hold no comments; and by the
  reviewer, pending the owner, `redundant_pub_crate` (contradicts `unreachable_pub`), `significant_drop_tightening`
  (proposes changes that do not compile or release a lock too early) and `unused_result_ok` (`.ok();` is allowed only
  where `xtask/src/allowed.rs` lists the place).
- **Private words:** the check is for real data that must never be committed. The owner's user name is no private word:
  whether a public name may stand is the reviewer's judgment when it reads the diff, and that name may stand as who made
  a commit.
- **Telemetry:** sift and the libraries it loads send none.
- **What a person is told:** whatever matters to the person is said, in one line. A command that did what was asked
  ends with success and names what it cut off or left undone, as `sift serve` does after `sift stop`; a failure is for
  a fault.
- **Where models run:** one agent a user and machine holds every model and decides alone what lies on which device; an
  engine holds none. Kinds of work are weighed alike, by the work done in the time: what is quick goes first and long
  work comes last without holding anything up. A model stays five minutes at first, then as long as the gaps between
  searches say, and leaves at once when its memory is wanted; the system's file cache is the only copy in main memory.
  Models run through ONNX Runtime alone, with no native code of the project's own, and users on macOS are kept in mind.
- **Documents enter once:** a document with pages to read is held until every page is read or refused and then enters
  the store in one step; that such a document takes longer is accepted, since a whole store is synced anyway and the
  long-running documents gather at the end (2026-12-27; the next stage of the rework).
- **No fixed limits:** where a measurement can decide, no limit or timeout is written into the code. A search has no
  budget and is never cut short for time. A fixed threshold stands only against what no longer answers: a worker, an
  agent or a load that gives no sign of life is taken for hung and ended.
- **Tests of the gate and of speed:** a test of the gate is functional, deterministic and reliable; what measures speed
  is advisory, runs apart and fails no bar.
- **Models:** every model is provided by the project as a package on Hugging Face, under the owner's account. The
  reviewer uploads a package as private once its model is fixed, and it becomes public on the owner's word. A user packs
  nothing, and the project publishes no engine bound to a GPU.
- **How sessions work:** work goes to the least model that does it well, the reviewer checks what comes back and
  rewrites what falls short, and sub-agents never commit. For the questions of other sessions the reviewer decides as
  the owner would, records it, and puts before him only what it is unsure of or what is his alone. While several
  sessions write at once, one of them runs every bar. Measurements stay as small as decides the question, and the
  reference knowledge base is built last.
