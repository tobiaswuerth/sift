# Contributing

Bug reports and feature ideas are welcome as [issues](https://github.com/tobiaswuerth/sift/issues); security problems
go to [SECURITY.md](SECURITY.md).

## Setup

```bash
git clone https://github.com/tobiaswuerth/sift
cd sift
uv sync
uv run pre-commit install
```

`pre-commit install` installs the hooks for merge commits too, which a merge without conflicts would otherwise
leave unchecked: a clone set up before that runs it once more.

A Rust extension, the crate in `native/`, builds, merges and searches the lists of the keyword index, clusters the
passages into their topical order, and scans the codes of the vectors for semantic search. Install
[rustup](https://rustup.rs) and a C compiler first: `uv sync` builds the extension, and builds it again whenever the
crate changed. `rust-toolchain.toml` names the toolchain, which rustup fetches on the first build. Every package carries
the licences of the crates built into the extension, in `native/THIRD-PARTY-NOTICES`: after a change of the crate's
dependencies, `python -m tools notices --write` regenerates that file.

## The gate

```bash
uv run --locked --only-group gate nox
```

It runs every check a change must pass and stops at the first that fails: `lint` (pre-commit hooks, `cargo fmt` and
clippy on the crate, the licence notices of its crates, and import contracts; it refuses files git neither tracks nor
ignores), `types` (basedpyright for Linux, macOS and Windows, each as Python 3.12 and 3.15), `tests-3.12` and
`tests-3.15` (100% line and branch coverage of `sift` and `tools`), `lowest` (the lowest versions sift allows, installed
afresh on each run, and `python -m tools floors` holds each to the version `pyproject.toml` names), `kernel` (the
crate's own tests and the tests of Python that reach it, with every line of the crate run by one of them), `package`
(the wheel and sdist hold the tracked sources and nothing else, and the installed commands run). One session: `uv run
--locked --only-group gate nox -s types`. `--locked` refuses a `uv.lock` that `pyproject.toml` has outgrown, where a
plain `uv run` would rewrite it first and pass. CI runs these sessions too, the tests on every Python from 3.12 to 3.15
on Linux (x86 and ARM), macOS and Windows, which no local run covers, and on Python 3.12.0 itself, uv's own build of it
(`nox -s oldest`). CI also builds the wheels a release would publish, one for each of those platforms, as the release
builds them (`.github/workflows/wheels.yml`). Every session installs its packages on its first run (`kernel` its
coverage tool and the crates too), `lowest` and `package` on each run, so those two always need the network. No session
runs the lowest SQLite sift allows, 3.38: every Python build brings a newer one. On Windows, turn on Developer Mode
first: without the right to make symbolic links the tests of linked files are skipped, and the lines only they run fail
the coverage check.

Before a release, `nox -s explore` runs the property tests with fresh random examples, 2,000 each, and 200 at least for
those that build stores (`few` in `tests/examples.py`); the gate runs them derandomized. And `nox -s real` runs the
default models, from the Hugging Face cache or downloaded: it indexes a few notes and a scan with OCR, embeds them and
searches them three ways, and on a CUDA GPU checks that the models rest and come back. Its session has CPU PyTorch; for
the GPU, run `python -m tests.real_models` where PyTorch has CUDA. Tests run on at most 8 workers: each worker imports
every test module, the model libraries among them, and on 32 threads more workers made the suite slower (35 s on 8, 101
s on 32).

## Where things are

`src/sift` in layers, each importing only those after it; [architecture.md](architecture.md) says what they do.

- `interfaces`: what talks to the outside. `cli` (the commands and what they print), `mcp` (the agents' tools),
  `server` (the home process: its gate, jobs and routes), `web` (the UI's pages), `worker` (a GPU lent to other
  machines), `console` (colour, progress), and `acts`: the one table of what sift can do, which all of them call.
- `app`: the use cases, one module each: index, embed, search, query, links, import, move.
- `retrieval`: keyword search over the stored postings and vector search over the codes. `ingest`: listing a
  folder and reading its files, the readers' processes among them.
- `storage`: all SQL: the catalog, a collection's store and its layout, the keyword index, the vectors, the lock
  of the one writer. `inference`: the models, where they run, and the worker's client.
- `remote`: other machines: the connection pinned by a machine's key, asking another home, and the pings that say
  which machines answer.
- `domain`: what needs no I/O: passages, tokens, the query grammar, the postings' and codes' formats, ranking.
- `api`: the requests and answers every interface speaks, the errors with their codes, and their JSON.

`sift.settings` reads the environment; `sift.late` loads a module when it is first needed, so that a command
starts without the model libraries.

## Rules the checks hold

- No comments and no docstrings: names, types, tests and structure carry the meaning (`python -m tools prose`).
  An exception needs a maintainer's approval and an entry in `tools/prose_allowed.toml`.
- `sift.api` and `sift.domain` hold pure functions and immutable values: no I/O, no result of a call left unused.
  Module-level values are immutable everywhere; no module has more than 400 lines, no class more than 10 methods
  (`python -m tools shape`, the import contracts, basedpyright).
- Every name of sift is used in sift, and no function is written twice, in sift, its tools or its tests: what two
  places need is kept where both can import it (`python -m tools dead`, `python -m tools twins`).
- Packages import only those below them: interfaces, app, retrieval and ingest, storage and inference, remote,
  domain, api.
  No module imports one that imports it (`[tool.importlinter]` in `pyproject.toml`).
- SQLite, the model libraries, the document converter and worker processes are each imported only in their own module
  (the import contracts).
- sift imports only packages `pyproject.toml` depends on, and the stubs in `typings/` name only what their packages
  have (`python -m tools imports`, `python -m tools stubs`, which the lint session runs where sift is installed).
- Tests pass fakes and values in; `monkeypatch` is not used, and no test reads a clock: what costs time is counted
  (`python -m tools idioms`, which also holds lessons of earlier bugs: each of its findings names the fix).
- sift reads its environment only in `sift.settings`, and only `sift.interfaces` imports that module: the use cases and
  the core take values (`python -m tools idioms`, the import contracts).
- A character that shows as nothing, or as another, is written as an escape (`"\N{ZERO WIDTH SPACE}"`), never as
  itself (`python -m tools idioms`).
- The tokenizer's table is generated from SQLite's FTS5 (`python -m tools fts5 --write`), and a test checks that it
  matches.
- Stores need SQLite 3.38 or newer (STRICT tables, the JSON functions built in); an older one is refused with what to
  do. A store's layout changes by a numbered migration appended to `LAYOUT`, never by editing one a release has shipped.
  Each migration says what a sift that does not know it may still do with the store (`Older`): nothing, which is the
  default; read it; or read and write it, as when an index is added. The store records the answer, and an older sift
  goes by it. A change of the keyword index's bytes or of the tokenizer's table raises `FORMAT`: an older sift then
  refuses that index and says to upgrade, where it would otherwise rebuild it in its own format.
- Published text names no machine's model, and prose is wrapped as the code is (`python -m tools text`).
- A bound is a module constant named `MOST_*`, `FEWEST_*`, `LEAST_*`, `*_SECONDS`, `*_BYTES` or `*_LENGTH`, or a field
  of a class named so in lower case, beside what it bounds; [limits.md](limits.md) lists them all, regenerated by
  `python -m tools limits --write`, and a test checks that it matches the code.
- No check is silenced. A suppression needs a maintainer's approval and is scoped to one rule in one place.

## How changes are made

- A failing test of the behaviour first, through public functions; then the change.
- User-visible changes go under "Unreleased" in [CHANGELOG.md](../CHANGELOG.md).
- Measurements in docs state the hardware by kind (a GPU, 8 CPU threads), not by model.

## Releasing

Set the version in `pyproject.toml` and move the "Unreleased" changes under `## [VERSION] - YYYY-MM-DD`, dated the
day of the release, in a pull request: the release workflow refuses a version without that section, or with an empty
one, before it builds anything (`python -m tools release notes VERSION` prints what it would publish). Once CI passes
on its merge commit, the release workflow builds the sources and a wheel for each platform from that commit (Linux's
in a manylinux image, so that they run where glibc is 2.28 or newer), publishes them to PyPI by trusted publishing
only when the set is whole (`python -m tools release files FOLDER`), tags the commit and creates the GitHub release,
marked a pre-release for a, b, rc and dev versions. If a job fails after PyPI took the package, re-run only the
failed jobs.

Dependabot moves the packages, the crates, the actions and the hooks, each to a release a week old. It reads neither
the manylinux images nor rustup's checksums in the wheels workflow: the weekly audit fails once a release of those a
week old is newer than the one pinned, and names what to set (`python -m tools pins`). Nothing tells of newer
releases of the rest, which are moved by hand: the Rust toolchain in `rust-toolchain.toml`, the uv of the
workflows (setup-uv's `version`), pip-audit and cargo-audit in the audit workflow, and twine and cargo-llvm-cov in
`noxfile.py` and the wheels workflow.
