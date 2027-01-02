# The gate

What `cargo xtask gate` and `cargo xtask bar` check is their code: `xtask/src/steps.rs` lists the steps, and the
tables beside it say what is allowed where. `AGENTS.md` holds what a person has to know to work with the gate;
this page holds how it works inside: what the bar adds, how a push is read, how the gate guards itself, what the
guard and the checks cannot see, and which files the gate owns.

## The bar

`cargo xtask bar` runs the cheap steps, the ratchet (every package of `RATCHET` in `xtask/src/ratchet.rs`
held to structure, lint and full coverage, and every test of a crate under `crates/` signed; the gate tool's own tests
are held by the seal), the check that the guard is placed and called, and the checks of what is staged. These three
only the bar has: a tree is whole when the bar passed on it, not the gate alone. The hooks run it (`git config
core.hooksPath hooks`). A tree that passed is stamped in the git folder of its checkout, for the gate tool that judged
it, and on a stamped tree only the steps that look beyond the tree run again. While something is staged, the working
tree has to be what the commit will hold: no tracked file that differs from the index and no untracked file that the
tree's own `.gitignore` does not name. The bar is started through `cargo xtask`, so that it is as new as its sources.

## A push

goes through `hooks/pre-push`, which asks the address pushed to what it holds and reads the commits it
lacks, with their messages, the names of their files and who made them, a tag's text with the tags behind it, and the
name pushed to, for private words; what a commit adds, its message and a tag's text also for machine paths and
secrets. An address that does not answer refuses the push; so does a branch that moved on at the address since it was
last fetched, where something would leave: fetch first. A name whose tip is no commit and a commit with more than two
parents are refused, since no scan reads what they hold. A tip that the address lacks leaves only from a clean
checkout whose tree passed the bar. A first push of the whole history to a new place is read whole, by today's rules.

## Private words

`private` refuses a word of `.git/info/private`, the owner's list outside the repository, and a
path of a machine (a folder on a drive or in a home), but in the files `xtask/src/machines.rs` lists, whose paths are
made up and which the reviewer reads. The list is the owner's alone: an agent never prints or edits it and names a hit
by its number. An entry is found across line ends and runs of blanks and through the unseen letters that copying
brings along (soft hyphens, zero-width letters, direction marks, variation selectors: the table in
`xtask/src/texts.rs`); another unseen letter, a letter composed otherwise or one taken from another script hides it. A
file that begins with the mark of UTF-16 or UTF-32 and reads whole as such text is refused in the tree, as staged and
in a push, since the scan for secrets cannot read it.

## Turns

A run that builds or tests, and the commands `prove` and `mutants`, take the turn of the repository, which
every worktree shares: a later run says whom it waits for and waits in line, up to forty minutes for each run before
it. When a run was killed, the next one waits until what it started has ended.

## Advisories

`advisories` asks the crate index and fetches the advisory database; `dependencies` checks against the
local copies and fails once they are older than seven days.

## Proof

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

## The seal, the records and the leaves

The gate guards itself. Its files (`SEALED` in `xtask/src/seal.rs`) are sealed in `proof/seal`; each crate's public
interface is recorded in `proof/api/<crate>.txt`, its tests with their helpers and golden files in
`proof/expectations/<crate>.txt`. Only the reviewer changes them and records them again (`cargo xtask seal`, `api`,
`sign`), saying why in the commit. A place that needs a leave (a wait without a deadline, a swallowed error, a field
without a bound) stands in `xtask/src/allowed.rs`, `xtask/src/unbounded.rs`, `xtask/src/unbounded_above.rs` or
`xtask/src/sized.rs` (for the planner, the models, the worker, the links and the agent in `xtask/src/allowed_models.rs`
and `xtask/src/unbounded_models.rs`, for the worker protocol in `xtask/src/unbounded_talks.rs`, for sync in
`xtask/src/unbounded_sync.rs`) with its reason and the hash of the code that the reason rests on, and lapses when that
code changes. To renew an entry, read its reason against the code as it is now, mend the code or the reason where it no
longer holds, put in the hash the fault prints and run `cargo xtask seal`. In a reason a function is written with its
brackets or in backticks and a constant in capitals, so that the entry follows them.

## The guard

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

## What the guard cannot see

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

## The files the gate owns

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

## What the checks do not see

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

Whether a call can fail is told by the name of its function, and a name counts only when every function of that name
returns a Result. So an error lost through `unwrap_or`, `unwrap_or_default`, `map_or`, `let _` or `drop` passes where
a function of the same name elsewhere cannot fail, and a new function that cannot fail takes its name out of the check
(#731).