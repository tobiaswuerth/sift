# Status

What exists on 2026-12-19 on the branch `home-serve`, what is proven, where it falls short of [scope.md](scope.md), what has become redundant, and the order of
work.

## 1. Built

About 13,900 lines in thirteen crates.

| Area | Built |
|---|---|
| Text and words | The passage cutter; word rules; the query language; `where` over fields; a key per passage (its text under its heading path) |
| Store | A container in blocks of 64 KiB, written front to back; sections spooled to disk past 16 MiB; the manifest with a format number and the rules of each segment; catalog, publishing, the sweep, the lock |
| Index | Text, word index, row table and two sorted key tables (content hashes, passage keys), all read by range through sparse indexes; dead rows; vectors as sign bits and codes |
| Merges | Streaming, with memory that does not grow with the segments; run as a stage of the sync and after it; vector files of a segment joined into one; published only when the merged segments are unchanged |
| Search | Both legs, fusion, a ranking stage after fusion, spans, sizes, `absent`, `partial`, copies, 20 phrasings, `compact`, `fields`; `read` with `outline`, `find` and `fields` |
| Sync | Listing, stamps and hashes, Markdown, text and JSON Lines, the chain of stages, vectors attached in parts; a change of rules derived beside the state that serves; encodings kept by passage key |
| Model | Four model families read from their published folders; forward passes on candle for CUDA and CPUs; the worker over pipes and TCP; an encoder and a ranker as separate interfaces; a search ahead of bulk |
| Engine | Home and configuration, one engine per home started by the first call and ended when idle, syncs in the background, model slots that free the GPU after five idle minutes, remote collections through a port, `status` |
| Doors | The loopback door and a network door on `hyper` and `tokio`: a head within 5 s and 16 KiB, a body within 5 s and 1 MiB, 64 calls at once and 503 past them, a status by kind of fault (400, 401, 404, 405, 500, 502); every JSON body a `serde` type that refuses unknown keys, the engine's configuration and door file included; MCP over typed messages; the client with typed replies |
| Proof | A reference scorer that word search must equal; fakes for clock, files and model; the gate of [AGENTS.md](../AGENTS.md): checks on the syntax tree (attributes from a list, paths resolved through their imports, shapes, the module hierarchy, names, waits and swallowed errors), rules for tests and their expectations, a schema for crate manifests, no configuration beside its own, approved and audited dependencies, a ledger that owes mutation and attack for changed functions, a seal over its own files, a guard for sub-agents, commit hooks that check what is staged and the message. Reviewed by an adversarial agent on 2026-12-19; its 22 findings are fixed but one left to the owner (section 5). The gate's own code mutated whole (1,146 mutants): every survivor is killed by a test or shown equivalent |

## 2. Proven, and not

The tests (14,400 lines, 698 at commit c29e26e) were written against the interfaces before this tree and do not
compile; the gate's steps `lint` (of tests), `tests`, `mutants`, `attack`, `package` and `packaged` have not run on
it. It is committed along the way, on the owner's word of 2026-12-18.

| What | How it was checked |
|---|---|
| The whole tree | Type check; the linter over libraries and programs; the gate's steps `format`, `structure`, `dependencies`, `unused`, `secrets` |
| Engine start, the doors, the calls | By hand on small fictional folders: add, sync, search (words, quoted text, prefix, `where`, an absent word, `compact`, `fields`, two phrasings), read (lines, outline, a record, fields), collections, status, a change and a removal, MCP (every kind of message, malformed ones included), HTTP (each status, a body past 1 MiB, a stalled head and body, 200 calls at once, 66 open connections), a remote collection through another home's network door, broken configuration files, stop |
| Merges during a sync | By hand: 320,000 fictional records synced in 2.3 s with one merge of eight segments; search, read and filter correct afterwards |
| Not exercised at all | Anything with vectors (attach, join, merges of encoded segments, encodings kept by key); the ranking stage with a model; the idle release with a model; sections past 16 MiB; a change of rules; rows that die while a merge runs |

## 3. Falls short

In the order of what it costs the requirements.

| | What | Measured or read in the code | Needs |
|---|---|---|---|
| 1 | Nothing of this tree is under test | Section 2 | Tests written anew, the gate green, then commits by concern |
| 2 | A first build at size is unproven: merges during a sync, streaming and reads by range are built and were run on 320,000 records only | 4,100 segments at 135 million passages was the state before [M 8] | Step 7 of section 6 |
| 3 | The model runs at a quarter of what the GPU allows | 95,000 against 362,000 tokens/s on real text; 149,000 against 350,000 on uniform batches [M 6] | [engine.md](engine.md) 4 |
| 4 | A search does work per row: every sign bit is scanned, 1,600 candidates per vector file are ranked by codes read one at a time, the filter is rebuilt per phrasing, whole word lists are read | 17 GB of sign bits [M 9]; fast only on small collections [M 7] | [storage.md](storage.md) 2, second table |
| 5 | Only Markdown, text and JSON Lines are read | | [documents.md](documents.md) |
| 6 | The ranking stage has not run with its model: Horizon multilingual-reranker-base is chosen [M 13], but no ranking model has run through the engine | [M 13] | The runtime of [engine.md](engine.md) 4 |
| 7 | The store is as large as its sources | 360 GB for 190 GB [M 9] | [storage.md](storage.md) 2 |
| 8 | A sync feeds the model at 75-80% of its speed and runs words before meaning | [M 7] | [engine.md](engine.md) 2, 3 |
| 9 | The tool definitions hold 4,874 characters, about 1,200 tokens at four characters a token (not counted with a tokenizer): above the target of 1,000 | Read from `tools/list` | Shorter descriptions, weighed in the agent test (O1) |
| 10 | Doors and workers speak plain HTTP and TCP with one token for everything | | R10 |
| 11 | A source cannot be pointed elsewhere without erasing the store; skipped files are counted, not named; a damaged file fails its collection | | [scope.md](scope.md) 1, the maintainer |
| 12 | `OR` is read as nothing; quoted text is checked in at most 20,000 passages a segment; words count for a phrasing's first 64 | | O3 |
| 13 | A sync holds 16 bytes in memory per path listed; `added` counts documents and `unchanged` counts files | Read in the code; seen in a run | Hardening |
| 14 | The code does not meet the gate as fortified on 2026-12-19 | 92 tuples, 52 errors turned into nothing and 7 waits without a deadline, 35 crate roots that hold code, 21 modules using one declared after them, 6 functions past 10 paths, 6 types past 10 methods, 6 participles, 2 crates testing with a higher layer, 3 repeats, 266 findings of the arithmetic lint (not counted again); of the tests: 13 crates with several test programs, 79 weak assertions, 15 tests without one, 12 that sleep or read the clock, 7 that set a home themselves, 13 hostile-input tests owed; no public interface recorded yet | Cleaned crate by crate by cheaper models, reviewed |

## 4. Redundant

Removed once the runtime of [engine.md](engine.md) 4 runs in the worker, on the owner's word of 2026-12-19 (TensorRT
was benchmarked before); nothing of it is removed earlier, since it is the only runtime until then.

| What | Why |
|---|---|
| The forward passes in `infer` (about 850 lines) and the tensor library, with four of the nine crates `deny.toml` allows in two versions (`hashbrown`, `thiserror` and `thiserror-impl` 1, `cpufeatures` 0.2) and both licence exceptions (`libloading` under ISC, `foldhash` under Zlib) | One runtime runs every model on every device; the other five second versions come from the tokenizer, `rand` and `tempfile` and stay |
| Reading a model's published folder with its module list | A model package replaces it |
| Three of four model families | With packages, a family is data, not code |
| The hand-fused kernels | A prototype outside the repository; left out [M 6] |

## 5. Owed

- Tests for every scenario of this tree: engine start and idle exit; the idle release of a model; `compact`,
  `fields`, long phrasings and lean answers; the ranking stage; the container written front to back and the spool;
  readers by range; the streaming merge; merges and joins during a sync and their commit rules; encodings kept by
  key; a change of rules derived beside the serving state; the manifest's format; the faults and their HTTP
  statuses; the reply codec's round trip.
- Mutation of changed logic: a first run stopped at 219 of 981 mutants; nothing since has had any. A second
  agent's attack on the same code.
- Every crash point of publishing and merging enumerated; fuzzing of the query language, `where`, store files and
  protocol frames.
- Anything at scale [M 12]; the agent test (O1).
- Two things seen and not reproduced: gate timeouts while other heavy jobs ran, and a fresh server not answering
  for about 20 s while the model loaded.
- For the owner: whether coverage counts regions as well as lines (the stable tooling measures regions, not
  branches; it would owe a test for every error path, `?` included); and the hook setting that runs the guard for
  every tool from its sealed copy, which the session could not change itself.
- Found by the repository review of 2026-12-19 and checked in the code, each owed a failing test, then its fix:
  a damaged newest manifest makes every later publish fail on the name it holds (store `publish`); a home that lost its `sift.json` has every store erased
  when the engine opens (engine); `add` erases an orphaned store before the new origin is checked (cli `settle`);
  a peer's stage time beyond a duration's range panics the client (serve `wire/replies`); a failed send leaves the
  worker's calls waiting their whole deadline, and a reader that does not start leaves the writer's join hanging
  (encode `link`, `worker`); urgent calls wait behind a full bulk queue, a slow greeting holds the one listener and
  the worker's token is compared by `==` (infer `serve`); short reads are taken as shorter tables (index `sorted`, `rows`); field values `nan` and `inf` count as numbers (search
  `fields`); file names that are not Unicode are listed under a name that cannot be opened (sync `folder`); tokens
  print through a derived Debug; and numbers with meaning that lack a name (index widths, search and sync messages, the command line's default size, serve `token`).
- Found by an adversarial agent against the command line on 2026-12-19, each owed a failing test, then its fix: a
  hit inside a line of a megabyte is omitted at every size, while `read` returns the line whole (passages or
  search); a word that no document holds reports a passed deadline after a quarter second and returns unrelated
  passages (search); a pointer that is malformed is told as no document held, lines past the end and an empty
  document as a pointer naming no lines, and a JSON Lines id holding `:` gives a pointer that cannot be read back
  (`read`); a JSON Lines number past 64 bits is read as a float, shown as `1e+29` and compared at its precision (sync
  `records`); field names that no
  document holds are taken by `--fields` without a word, and JSON Lines values that are objects or nested lists
  are dropped without one; a file in UTF-16 is indexed as garbled text and not reported (sync).
- For the owner, from the same attack: a quoted `*` in `where` is still a wildcard and a value cannot hold a quote,
  as no escape exists; front matter is read as a small part of YAML, so block texts (`|`, `>`), quoted commas in
  lists, quoted keys and trailing comments come out as written. [documents.md](documents.md) could name the part
  that is read, or the reader could take more. Also: where text and numbers mix in one field, `where` can order them
  in a cycle (9 < 10 < `1a` < 9), since numbers compare as numbers and text with a number as text; and a mark
  that is invisible after a prefix's `*` makes the prefix refused.
- For the owner: an adversarial agent ran about 900 calls against the guard on 2026-12-19. What it found about
  git, the gate files' spellings on Windows (trailing dots, streams, UNC and Unix forms of the root) and the
  common writers and PowerShell aliases is closed. What stays open is in the nature of a list of refusals: a
  program the list does not name, a path built in the shell (variables, globs, `cd ..`), 8.3 short names, and an
  interpreter running a script file. The seal catches any such change when it is committed; a guard that lets a
  sub-agent run only listed commands would close the rest.
- For the owner: the seal and the ledger hash with FNV-1a, which a sub-agent could collide on purpose; a
  cryptographic digest would take a dependency edge for `xtask` (`blake3` is already in the workspace).
- sched, proto and store are cleaned like sift-core (2026-12-19); proto joins the ratchet. What keeps the other two
  out: the places below; one tuple left in store, `packed`, whose 23 callers in index and sync change with those
  crates; and in store the branch for a lock that fails other than by contention, which no test reaches. A pool
  whose later thread fails to start now stops the started ones, but no test shows it: that needs a seam for
  spawning threads, a function the pool is given, for the owner to approve. The pool's tests and `rest` measure
  with the real clock, which the test rules forbid and the gate does not see.
- Found by an attack on stores and syncs through the command line (2026-12-19), each owed a test, then its fix: a
  segment file swapped with another segment's, of this store or another, is read as its own and returns wrong hits,
  as a file carries no mark of the segment and store it belongs to (a store format matter, for the owner); `sync`
  reports done over a store it cannot read, since it reads no unchanged segment, and never rebuilds a damaged store,
  while `status` lists none as broken; one damaged file leaves the whole collection out; damage gives exit 1 to one
  search and exit 0 with a note to another; a read-only store and a stop during a sync are told by bare system
  errors; a store without a manifest answers with no hits and no word that it is empty. Fixed at once: a folder in
  `seg/` or `tmp/` jammed the store, and a stray `MANIFEST-` name that publish cannot have written (too long, empty,
  led by zeros) broke it; both are now swept. A container's leading magic is not checked, which loses nothing, as
  every block and the footer carry checksums. The attack's syncs of 2,000 files, of 50 MB files, of two collections
  at once and of files changing meanwhile all came out whole.
- Found by the review of the cleaned crates (2026-12-19) and left, each owed a test, then its fix or the owner's word:
  a heading joins the passage after it past the most words, and a run of headings is bounded only by bytes (core
  `passages`, a ranking change to measure before and after); a field key holding `=` makes the same term as
  another key and value (core `fields`); a query of a megabyte is parsed in quadratic time before its words are
  counted (core `query`); a message may announce as many rows as it has bytes, each an allocation (proto);
  folders are not synced to disk on Windows, as the standard library offers no way (store `disk`); a spool that
  goes on after a failed spill would pour only its tail, which no caller does, as each stops at the error.
- index, sync and search are cleaned like sift-core (2026-12-19): lints, one test program each, the hostile tests
  of segments and records, every line covered but search's ranking, which needs a fake ranker (a test kit
  addition or a dev-dependency on proto, for the owner). Still owed: their proof by mutation and an attack; the
  public tuples whose callers span crates (`Rows::keyed`, `Cut.terms`, `Snapshot::place` and `places`,
  `List::hits`, `Report.failed`, `Answer.absent` and `steps`, `Refusal::Unread`, and the engine's copies), to be
  named together with the engine's and the doors' cleaning. Fixed on the way: short reads in the index are refused
  (through the store); a path a source lists twice is read once; a file name that is not Unicode is named as failed;
  a hit whose heading path or fields came late becomes a pointer instead of showing an empty heading path; field
  values `nan` and `inf` are text. For the owner: a file removed and restored, whose content no document held
  meanwhile, gets a new passage, where the test written with the code expected its old rows back; the test is left
  failing until the owner says which is meant.
- sched's mutation leaves eight survivors that differ only in timing, how long a thread naps or a dropped pool
  waits, or in the machine's count of cores; telling them apart needs a hook into the pool's waits.
- For the owner: the places that drop an error or wait without a deadline by design, to be listed in
  `xtask/src/allowed.rs` with their reasons if approved: the door's connection errors (one caller's broken call),
  its failed accepts (it pauses and goes on), its drain on close (at most 5 s, then the runtime stops) and its accept
  that waits for the next caller until the door closes; the host withdrawing its door file when it ends; and a door
  file that cannot be read, which counts as no engine running, so that a fresh engine replaces it; in sched, a job
  that unwinds leaves its slot empty (`alongside`, whose scoped threads are always joined, and the pool's urgent
  jobs); in store, a spool removing its leftover file when dropped, which the store's opening sweeps anyway.
- 92 dependency versions are recorded as exempt from audit (`supply-chain/`), most of them the tensor library, its
  CUDA bindings and generated Windows bindings.

## 6. Order of work

| Step | Delivers | State | Done when |
|---|---|---|---|
| 1. Server and interface | The engine started by the first call; the model off the GPU when idle; the additions of [interface.md](interface.md) 1 | Built; tests owed | A second caller finds the model loaded; a survey of 40 hits fits 4,000 characters; the GPU's memory is free five minutes after the last call |
| 2. Tests and gate | The tests of section 5, written by cheaper models and reviewed | The gate is fortified, reviewed and mutated; the doors are on `hyper`, `tokio` and `serde`. sift-core is the first crate cleaned to the gate: one test program, hostile input, every line covered, its functions mutated, and the defects an attack on it found fixed. The other crates' tests are not begun | The gate is green and the tree is committed by concern |
| 3. Runtime | The binding test; TensorRT in the worker for the embedding and the ranking model; the package tool; the feed | The binding test ran: the first route reaches the speed but not equal vectors [M 6]. The second route waits for the owner's approval of `unsafe` and NVIDIA's SDK | A sync on real text reaches 344,000 tokens/s, 95% of the model alone; every vector within cosine .9999 of the package's reference outputs; the model's tokens/s on a CPU on record |
| 4. Ranking | The ranking stage after fusion, with Horizon multilingual-reranker-base at 20 passages a phrasing [M 13] | Stage built; the model waits for the runtime | Fused nDCG@10 on the 12 sets rises as the screen measured, inside the time it measured |
| 5. A build that finishes | [storage.md](storage.md) 2, first table | Built; unproven at size | The numbers of that table; a sync of 10 million public abstracts ends with under 64 segments and under 4 GB of memory besides the cache |
| 6. A search that scales | [storage.md](storage.md) 2, second table: vectors, words, text, fields. The cluster test may start at once on vectors made in the harness | Not built, but for blocks of 64 KiB | The numbers of that table |
| 7. Documents | [documents.md](documents.md) 4: office files, mail and PDF text first, then pages in addresses, then the model screen and the reading model on TensorRT | Not built | A folder of mixed office files is found and cited by page; scans at a measured number of pages a second |
| 8. The reference knowledge base | A full sync and search at 135 million passages, on the owner's word: it reads 190 GB and writes about 270 GB | Not run | R3 and R4 hold as measured numbers; `status` names every file left out and why |
| 9. Hardening | Section 5; rows 11 and 13 | Not begun | Mutation and attack on record for every logic commit |
| 10. Optional parts | O1 first, each by its test | | |
