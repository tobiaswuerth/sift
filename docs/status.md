# Status

What exists on 2026-12-18 (commit c29e26e), where it falls short of [scope.md](scope.md), what has become
redundant, and the order of work.

## 1. Built

About 11,600 lines in twelve crates and 14,200 lines of tests; the gate holds 698 tests and every line.

| Area | Built |
|---|---|
| Text and words | The passage cutter; word rules; the query language; `where` over fields |
| Store | Container, manifest, catalog, text, word index, dead rows, publishing, the sweep, merges by tiers, the lock |
| Search | Both legs, fusion, spans, sizes, `absent`, `partial`, copies, 20 phrasings; `read` with `outline` and `find` |
| Sync | Listing, stamps and hashes, Markdown, text and JSON Lines, the chain of stages, vectors attached in parts |
| Model | Four model families read from their published folders; forward passes on candle for CUDA and CPUs; the worker over pipes and TCP; a search ahead of bulk |
| Server | Home and configuration, one engine per home, the loopback door, HTTP, MCP, a network door, remote collections, syncs in the background, `status` |
| Proof | A reference scorer that word search must equal; fakes for clock, files and model; the gate of [AGENTS.md](../AGENTS.md) |

## 2. Falls short

In the order of what it costs the musts. Rows 1 to 4 together mean: the engine works on collections of 10^5
passages and cannot yet build or search the reference knowledge base [M 9].

| | What | Measured or read in the code | Needs |
|---|---|---|---|
| 1 | A first build does not finish at size: segments of 32,768 rows merge only after the whole sync, each publish rebuilds the catalog in memory, and every open segment holds its row table and dictionary in memory | 4,100 segments at 135 million passages; tens of GB of dictionaries [M 8] | [storage.md](storage.md) 2, first table |
| 2 | The model runs at a quarter of what the GPU allows | 95,000 against 362,000 tokens/s on real text; 149,000 against 350,000 on uniform batches [M 6] | [engine.md](engine.md) 4 |
| 3 | A search does work per row: every sign bit is scanned, 1,600 candidates per vector file are ranked by codes read one at a time, the filter is rebuilt per phrasing, whole word lists are read | 17 GB of sign bits [M 9]; fast only on small collections [M 7] | [storage.md](storage.md) 2, second table |
| 4 | A change of rules empties the store when it is opened; another model is refused; nothing keeps an encoding across either | 33 hours to encode again [M 9] | R9 |
| 5 | The store is as large as its sources | 360 GB for 190 GB [M 9] | [storage.md](storage.md) 2 |
| 6 | A sync feeds the model at 75-80% of its speed and runs words, meaning and merges one after another | [M 7] | [engine.md](engine.md) 2, 3 |
| 7 | The first caller becomes the engine in its own process; when it exits, a sync in it ends and the next caller loads the model again | | [interface.md](interface.md) 5 |
| 8 | An agent cannot survey or see fields; the definitions name neither the limits nor the fields; a long phrasing is refused; empty parts cost tokens; the definitions hold 1,050 tokens | [M 7, 8] | [interface.md](interface.md) 1 |
| 9 | Doors and workers speak plain HTTP and TCP with one token for everything | | R10 |
| 10 | A source cannot be pointed elsewhere without erasing the store; skipped files are counted, not named; a damaged file fails its collection | | [scope.md](scope.md) 1, the maintainer |
| 11 | `OR` is read as nothing; quoted text is checked in at most 20,000 passages a segment; words count for a phrasing's first 64 | | O3 |
| 12 | Errors are strings in 43 functions; engine logic sits in the server crate; timeouts are written twice | A review on 2026-12-18 | Step 6 |

## 3. Redundant

| What | Why |
|---|---|
| The forward passes in `infer` (about 850 lines), the tensor library, and the nine doubled crates and two licence exceptions it brought | If the first route of [engine.md](engine.md) 4 passes its test, one runtime runs every model on every device |
| Reading a model's published folder with its module list | A model package replaces it |
| Three of four model families | With packages, a family is data, not code |
| The worker's message and forward pass for ranking | No search uses a ranking model (O8) |
| The hand-fused kernels | A prototype outside the repository; left out [M 6] |

## 4. Owed

- Mutation of changed logic: a first run stopped at 219 of 981 mutants; the three latest logic commits have had
  none. A second agent's attack on the same commits.
- Every crash point of publishing and merging enumerated; fuzzing of the query language, `where`, store files and
  protocol frames.
- Anything at scale [M 12]; the agent test (O1).
- Two things seen and not reproduced: gate timeouts while other heavy jobs ran, and a fresh server not answering
  for about 20 s while the model loaded.

## 5. Order of work

| Step | Delivers | Done when |
|---|---|---|
| 1. Runtime | The binding test; TensorRT in the worker; the package tool; the feed | A sync on real text reaches 344,000 tokens/s, 95% of the model alone; every vector within cosine .9999 of the package's reference outputs; the model's tokens/s on a CPU on record |
| 2. A build that finishes | [storage.md](storage.md) 2, first table: merges during a sync and streaming, the catalog by pages, row tables and dictionaries by range, R9 | The numbers of that table; a sync of 10 million public abstracts ends with under 64 segments and under 4 GB of memory besides the cache |
| 3. A search that scales | [storage.md](storage.md) 2, second table: vectors, words, text, fields, blocks. The cluster test may start at once on vectors made in the harness | The numbers of that table |
| 4. Server and interface | The engine started by the first call; the additions of [interface.md](interface.md) 1 | Definitions under 1,000 tokens; a second caller finds the model loaded; a survey of 40 hits fits 4,000 characters |
| 5. The reference knowledge base | A full sync and search at 135 million passages, on the owner's word: it reads 190 GB and writes about 270 GB | R3 and R4 hold as measured numbers; `status` names every file left out and why |
| 6. Hardening | Section 4; rows 10 and 12 | Mutation and attack on record for every logic commit |
| 7. Optional parts | O1 first, each by its test | |
