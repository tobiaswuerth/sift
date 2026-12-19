# Status

What exists on 2026-12-19 on the branch `home-serve`: how far each crate is, what is proven, where sift falls short
of [scope.md](scope.md), what waits for the owner, what is owed, and the order of work.

Marks: ✅ met · 🟡 partly · ❌ not yet · ⛔ waits for the owner.

## 1. Progress

15,300 lines of product code in thirteen crates, 1,300 in the test kit, 4,900 in the gate tool. What each area
does is described in the concept's own files; this section says how far each crate is from the gate of
[AGENTS.md](../AGENTS.md).

**By crate.** Six checks, each counted whole, half or not at all; Done is their share. Shape is the gate's
`structure` step (faults left), Lint the linter over product code and tests (findings left in product code),
Tests one test program that passes, Covered every line run by a test, Mutated and Attacked the ledger under
`proof/ledger`.

| Crate | Lines | Shape | Lint | Tests | Covered | Mutated | Attacked | Done |
|---|---|---|---|---|---|---|---|---|
| core | 1,572 | ✅ | ✅ | ✅ 140 | ✅ | 🟡 proven; the functions changed since are owed | ✅ twice | 92% |
| proto | 242 | ✅ | ✅ | ✅ 27 | ✅ | 🟡 proven; two functions changed since | ❌ | 75% |
| sched | 727 | ⛔ 3 | ✅ | ✅ 21 | ✅ | 🟡 8 survivors, all timing | 🟡 with the store, not attested | 75% |
| store | 1,416 | 🟡 2 | ✅ | ✅ 58 | 🟡 one branch | 🟡 6 survivors | 🟡 not attested | 67% |
| index | 2,183 | 🟡 6 | ✅ | ✅ 39 | ✅ | ❌ | ❌ | 58% |
| sync | 1,599 | 🟡 1 | ✅ | ✅ 74 | ✅ | ❌ | ❌ | 58% |
| search | 1,874 | 🟡 3 | ✅ | 🟡 127 of 128 | 🟡 all but ranking | ❌ | ❌ | 42% |
| model | 310 | ❌ 8 | 🟡 3 | 🟡 37 pass, three programs | ❌ not measured | ❌ | ❌ | 17% |
| encode | 420 | ❌ 15 | 🟡 6 | ❌ do not compile | ❌ | ❌ | ❌ | 8% |
| infer | 838 | ❌ 22 | ❌ 38 | ❌ do not compile | ❌ | ❌ | ❌ | 0% |
| engine | 1,685 | ❌ 18 | ❌ 19 | ❌ none written | ❌ | ❌ | ❌ | 0% |
| serve | 1,840 | ❌ 41 | 🟡 14 | ❌ do not compile (3,600 lines) | ❌ | ❌ | ❌ | 8% |
| cli | 610 | ❌ 26 | 🟡 6 | ❌ do not compile (800 lines) | ❌ | ❌ | ❌ | 8% |
| test kit | 1,343 | ❌ 12 | ❌ 34 | 🟡 one of its programs does not compile | | | | |
| gate tool | 4,852 | ✅ | ✅ | ✅ 214 | ✅ | ✅ whole, 1,146 mutants; no ledger yet | 🟡 reviewed twice, the guard attacked | 92% |

The ratchet (`RATCHET` in `xtask/src/ratchet.rs`) holds core, proto and the gate tool. The full gate is red until
every crate is clean; the bar a commit must pass is the ratchet.

**By step of section 6.** Estimates, not measurements.

| Step | Done | Left |
|---|---|---|
| 1. Server and interface | 🟡 70% | Tests of the engine, the doors and the command line |
| 2. Tests and gate | 🟡 45% | Six crates and the test kit to clean; proofs and attacks from sched upward |
| 3. Runtime | ⛔ 15% | The binding (section 4, D1); then the worker, the package tool, the feed |
| 4. Ranking | 🟡 40% | The model through the runtime; a fake ranker for the stage's tests |
| 5. A build that finishes | 🟡 60% | Its numbers at size |
| 6. A search that scales | ❌ 5% | Everything but the block size |
| 7. Documents | ❌ 0% | Everything |
| 8. The reference knowledge base | ❌ 0% | The run |
| 9. Hardening | 🟡 20% | Section 5 |

## 2. Proven, and not

| What | How it was checked |
|---|---|
| core, proto, sched, store, index, sync, search (9,600 lines) | 487 tests in one program per crate, on fakes for clock, files and model, all passing but one (section 5, search); every line covered but one branch of the store's lock and search's ranking; hostile input drawn from a fixed seed for queries, filters, markup, wire bytes, frames, store files, segments and records |
| Word search | Equal to a reference scorer that scores every passage |
| Vectors with a fake model | Attached in parts, kept by passage key, carried through merges, refused for another model or width |
| A publish and a merge killed at any write | The last state stays whole and the next sync completes it |
| The gate tool | 214 tests; mutated whole; reviewed by two adversarial agents |
| Engine start, the doors, the calls, a remote collection, MCP, the HTTP limits | By hand on small fictional folders, last on 2026-12-19 |
| Merges during a sync | By hand: 320,000 fictional records in 2.3 s with one merge of eight segments |
| Not exercised | The engine and the doors by any test; a real model (embedding, ranking, the idle release); the ranking stage; anything at size [M 12] |

## 3. Falls short

In the order of what it costs the requirements.

| | What | Measured or read in the code | Needs |
|---|---|---|---|
| 1 | The engine, the doors, the command line and the model worker are under no test | Section 1 | Step 2 |
| 2 | A first build at size is unproven: merges during a sync, streaming and reads by range ran on 320,000 records only | 4,100 segments at 135 million passages was the state before [M 8] | Step 5 |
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

## 4. Waits for the owner

Each with what the reviewer proposes (2026-12-19).

| | Decision | Proposed | What hangs on it |
|---|---|---|---|
| D1 | How TensorRT is bound. The second binding test ran [M 6]: no released combination gives 344,000 tokens/s with equal vectors without TensorRT's own interface. Three ways stand: (a) ONNX Runtime with NVIDIA's TensorRT RTX provider: equal vectors, 270,000-281,000 tokens/s (78-82% of the speed wanted, 2.8 times today's), no `unsafe`; (b) the same with TensorRT's own provider once ONNX Runtime releases the merged correction that lets TensorRT 10 follow the graph's precisions, or now on a build from source: speed not measured; (c) an own binding: the measured 362,000, at the price of `unsafe`, a shim in C++ and a build script, which the gate refuses, and NVIDIA's SDK at build time | (a) now, with (b) as one option to switch once it is released and measured: one runtime for GPUs and CPUs, no exception in the gate, and all of the right column leaves in one change. (c) only if (b), measured, stays under the speed wanted. Either of (a) and (b) needs the `ort` crate, today a release candidate (2.0.0-rc.13), and NVIDIA's provider library beside the worker | Steps 3 and 4. Also what goes once it runs in the worker, on the owner's word of 2026-12-19: the forward passes in `infer` (840 lines) and the tensor library with four of the nine crates `deny.toml` allows twice and both licence exceptions; reading a model's published folder; the families a package makes data. None of it is redundant earlier: it is the only runtime |
| D2 | The places for `xtask/src/allowed.rs`: 31 in the code drop an error or wait without a deadline | Four kinds belong on the list: last words to the error stream or a log; teardown in a drop, behind an explicit close that passes its error on; a drain that has a deadline of its own; the door going on after one caller's broken connection or a failed accept. The rest is fixed in the code: a parse that loses its cause carries it (nine places); a job that unwinds hands its cause to the caller instead of an empty slot, as the chain already does; an answer that cannot be written fails the exit code on standard output and ends the loop on MCP; a door file that cannot be read is told apart from one that is missing or broken; the sync's wait, bounded by its patience, gets a name the check does not take for an unbounded one | sched, store, encode, engine, serve and cli joining the ratchet |
| D3 | How the gate records a mutant no test can tell from the original: sched's eight differ only in how long a thread naps or a dropped pool waits; of store's six, two are equivalent and four (the syncs to disk, a private file, a folder) only a crash could show. `prove` records nothing while one survives | Make the mutant visible before excusing it: the pool's naps and its patience on drop as values a test sets, with a seam for spawning threads; a crash mode in the fake files that loses what was not synced, which proves I2 beyond a kill between writes; a file's permissions read back on Unix. What still survives goes into a sealed table in the gate, one row per function with its reason, bound to the function's hash so that it lapses when the function changes | sched and store ever settling their proof |
| D4 | A store file carries no mark of its segment and store: one swapped for another's is read as its own and returns wrong hits | The manifest names each file with its length and its footer's checksum, and opening a file compares them: a swapped or stale file is refused as damaged, whatever store it came from, and the container stays as it is. The manifest's format number rises; no store exists that would need carrying over | I3 |
| D5 | What a sync does with a store it cannot read. Today it reports done, never rebuilds, and one damaged file leaves the whole collection out | A store is derived data, so it heals: a search leaves out a segment that fails its checksum and says so in `partial`; the next sync drops it from the manifest and derives its documents again; `status` names what was damaged and what was rebuilt. One rule for the exit code: 0 whenever an answer was given, with `partial` saying what it lacks | [engine.md](engine.md) 7 |
| D6 | The query's edges: a quoted `*` in `where` is still a wildcard and a value cannot hold a quote; front matter is read as a small part of YAML; where text and numbers mix in one field they order in a cycle (9 < 10 < `1a` < 9) | Quotes make a value literal, `*` included; both quote marks delimit, and the one in use is written twice inside. An ordered comparison stays within one kind: a number in the query meets only values that read as numbers, a quoted value compares as text, which ends the cycle. Front matter through a maintained YAML parser, a dependency to choose and audit, instead of a larger subset written by hand; nested values are counted as not read | [interface.md](interface.md) 2 |
| D7 | The third model family (BERT and XLM-RoBERTa): neither the embedding nor the ranking model needs it; a small model for machines without a GPU might | Nothing now: it leaves with D1 either way, since a package makes a family data. The model for machines without a GPU is chosen then, by the CPU measurement step 3 owes | 110 lines in `infer` |
| D8 | The gate's own open points: coverage of regions besides lines; the seal and ledger hashed with FNV-1a where `blake3` is in the workspace; the guard as a list of what is allowed instead of what is refused; the hook in `.claude/settings.local.json` running the build's copy of the guard, not the sealed one; the three lints off pending approval; 92 dependency versions exempt from audit (`supply-chain/`), most of them the tensor library's | Lines stay the measure until the stable toolchain counts branches: regions count every `?` and would press code into the forms section 5 lists. `blake3` for the seal and ledger. The guard stays a tripwire and grows no further: a worker gets a worktree of its own and the reviewer takes only the paths its task names, which closes what no list of refusals can. The hook names the sealed copy, a setting only the owner changes. The three lints stay off: one contradicts a kept rule, one misleads, one is replaced by the list of D2. The exemptions are audited after D1, which removes most | |

## 5. Owed

Each defect owes a failing test, then its fix.

| Where | Owed |
|---|---|
| The gate | Faults are text, and the ratchet picks a package's faults by how the text begins: a fault type with its package would be sturdier. `mutants` and `attack` refuse to run while any crate lacks a ledger, so the ratchet's crates are not held to their proof by the bar. The gate tool has no ledger of its own. The home module of the test kit that the test rules name does not exist yet |
| Every cleaned crate | Ten places write through an option made into a loop, so a write to a place that does not exist is dropped without a word; 228 saturating operations, fine for counts, to be read once for offsets and lengths that should refuse instead; tag bytes without names in the store's entries. The public tuples whose callers span crates: `packed` in store; `Rows::keyed`, `Cut.terms`, `Snapshot::place` and `places`, `List::hits` in index; `Report.failed` in sync; `Answer.absent` and `steps`, `Refusal::Unread` in search; the engine's copies |
| core | A heading joins the passage after it past the most words, and a run of headings is bounded only by bytes (a ranking change, to measure before and after); a field key holding `=` makes the same term as another key and value; a query of a megabyte is parsed in quadratic time; a mark that is invisible after a prefix's `*` makes the prefix refused; I6 as a property test |
| proto | A message may announce as many rows as it has bytes, each an allocation; an attack |
| sched | A pool whose later thread fails to start stops the started ones, but no test shows it (a seam for spawning threads); a dropped pool waits five seconds for its threads and then leaves them; its tests and `rest` use the real clock, which the test rules forbid and the gate does not see |
| store | The branch for a lock that fails other than by contention; folders are not synced to disk on Windows; a damaged newest manifest and later publishes, to check again after the sweep's change |
| index, sync | Proof by mutation and an attack. A JSON Lines number past 64 bits is read as a float; values that are objects or nested lists are dropped without a word; a file in UTF-16 is indexed garbled |
| search | Proof and attack; a fake ranker in the test kit for the ranking stage. One test fails: a content removed and restored is written as a new passage where the test expects its old rows back. The code means to bring them back (`fixed` in the sync's run, `revived` in its merge) and does not, even with one dead row of eight; no test shows that path working. A hit inside a line of a megabyte is omitted at every size; a word no document holds reports a passed deadline after a quarter second and returns unrelated passages; `read` tells a malformed pointer as no document held, lines past the end as a pointer naming no lines, and a record id holding `:` cannot be read back; `--fields` takes unknown names without a word |
| engine | No tests. A home that lost its `sift.json` has every store erased when the engine opens; `status` lists no store as broken; a store without a manifest answers with no hits and no word that it is empty; damage gives exit 1 to one search and exit 0 with a note to another; a read-only store and a stop during a sync are told by bare system errors; tokens print through a derived Debug |
| serve, cli | Tests written before the doors moved to `hyper`, `tokio` and `serde` (4,400 lines) to be brought over. A peer's stage time beyond a duration's range panics the client; `add` erases an orphaned store before the new origin is checked; numbers with meaning that lack a name |
| encode, infer, model | A failed send leaves the worker's calls waiting their whole deadline, and a reader that does not start leaves the writer's join hanging; urgent calls wait behind a full bulk queue, a slow greeting holds the one listener and the worker's token is compared by `==`. Cleaned after D1, which replaces most of `infer` |
| Beyond a crate | Every crash point of a merge (I2); anything at scale [M 12]; the agent test (O1). Seen and not reproduced: gate timeouts while other heavy jobs ran, and a fresh server not answering for about 20 s while the model loaded |

## 6. Order of work

| Step | Delivers | State | Done when |
|---|---|---|---|
| 1. Server and interface | The engine started by the first call; the model off the GPU when idle; the additions of [interface.md](interface.md) 1 | Built; tests owed | A second caller finds the model loaded; a survey of 40 hits fits 4,000 characters; the GPU's memory is free five minutes after the last call |
| 2. Tests and gate | Every crate through the gate: shape, lint, one test program, every line, hostile input, mutation, attack | The gate is fortified, reviewed and mutated. core and proto are clean and in the ratchet; sched, store, index, sync and search are clean but for section 4 and their proofs; the other six are not begun | The gate is green |
| 3. Runtime | TensorRT in the worker for the embedding and the ranking model; the package tool; the feed | The binding test ran [M 6]; D1 | A sync on real text reaches 344,000 tokens/s, 95% of the model alone; every vector within cosine .9999 of the package's reference outputs; the model's tokens/s on a CPU on record |
| 4. Ranking | The ranking stage after fusion, with Horizon multilingual-reranker-base at 20 passages a phrasing [M 13] | Stage built; the model waits for the runtime | Fused nDCG@10 on the 12 sets rises as the screen measured, inside the time it measured |
| 5. A build that finishes | [storage.md](storage.md) 2, first table | Built; unproven at size | The numbers of that table; a sync of 10 million public abstracts ends with under 64 segments and under 4 GB of memory besides the cache |
| 6. A search that scales | [storage.md](storage.md) 2, second table: vectors, words, text, fields. The cluster test may start at once on vectors made in the harness | Not built, but for blocks of 64 KiB | The numbers of that table |
| 7. Documents | [documents.md](documents.md) 4: office files, mail and PDF text first, then pages in addresses, then the model screen and the reading model on TensorRT | Not built | A folder of mixed office files is found and cited by page; scans at a measured number of pages a second |
| 8. The reference knowledge base | A full sync and search at 135 million passages, on the owner's word: it reads 190 GB and writes about 270 GB | Not run | R3 and R4 hold as measured numbers; `status` names every file left out and why |
| 9. Hardening | Section 5; rows 11 and 13 of section 3 | Begun with the cleaned crates | Mutation and attack on record for every function |
| 10. Optional parts | O1 first, each by its test | | |
