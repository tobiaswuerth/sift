# Status

What exists on 2026-12-20 on the branch v4: how far each crate is, what is proven, where sift falls short
of [scope.md](scope.md), what waits for the owner, what is owed, and the order of work.

Marks: ✅ met · 🟡 partly · ❌ not yet · ⛔ waits for the owner.

## 1. Progress

18,136 lines of product code in thirteen crates, 1,745 in the test kit, 6,097 in the gate tool. What each area
does is described in the concept's own files; this section says how far each crate is from the gate of
[AGENTS.md](../AGENTS.md).

**By crate.** Six checks, each counted whole, half or not at all; Done is their share. Shape is the gate's
`structure` step (faults left), Lint the linter over product code and tests (findings left in product code),
Tests one test program that passes, Covered every line run by a test, Mutated and Attacked the ledger under
`proof/ledger`.

| Crate | Lines | Shape | Lint | Tests | Covered | Mutated | Attacked | Done |
|---|---|---|---|---|---|---|---|---|
| core | 1,676 | ✅ | ✅ | ✅ 151 | ✅ | ✅ proven again with capped lints | ✅ twice | 100% |
| proto | 247 | ✅ | ✅ | ✅ 29 | ✅ | ✅ proven again with capped lints | ✅ #176 | 100% |
| sched | 780 | ✅ | ✅ | ✅ 32 | ✅ | ✅ proven; one mutant listed (a lost wake-up's window) | ✅ #176 | 100% |
| store | 1,542 | ✅ | ✅ | ✅ 76 | ✅ | ✅ proven, Linux-only functions in WSL (#254) | ✅ #176 | 100% |
| index | 2,433 | ✅ | ✅ | ✅ 87 | ✅ | ✅ proven; five mutants listed as equal | ✅ #177 | 100% |
| sync | 1,692 | ✅ | ✅ | ✅ 112 | ✅ | ✅ proven; seven mutants listed (#169) | ✅ #177 | 100% |
| search | 2,089 | ✅ | ✅ | ✅ 182 | ✅ | ✅ proven; eight survivors listed (#170) | ✅ #178 | 100% |
| engine | 1,781 | ✅ | ✅ | ✅ 103 | ✅ | ✅ proven, every mutant caught (#171) | ✅ #179 | 100% |
| serve | 2,009 | ✅ | ✅ | ✅ 106 | ✅ | ✅ proven; three equal survivors listed (#172) | ✅ #179 | 100% |
| cli | 715 | ✅ | ✅ | ✅ 60 | ✅ | 🟡 2 Linux-only functions owe, the rest proven (#173) | ✅ #179 | 92% |
| model | 1,535 | ✅ | ✅ | ✅ 123 | ✅ | ❌ | ❌ | 67% |
| encode | 576 | ✅ | ✅ | ✅ 30 | ✅ | ❌ | ❌ | 67% |
| infer | 1,061 | ✅ | ✅ | ✅ 48 | 🟡 97.5% of lines (16 missed) | ❌ | ❌ | 58% |
| test kit | 1,745 | ✅ | ✅ | ✅ 15 | | | | |
| gate tool | 6,097 | ✅ | ✅ | ✅ 259 | ✅ | ✅ proven; six equal survivors listed (#175) | 🟡 reviewed twice, the guard attacked | 92% |

The ratchet (`RATCHET` in `xtask/src/ratchet.rs`) holds core, proto, sched, store, index, sync, search, engine,
serve, cli, model, encode and the gate tool, every line run. The full gate is red until every crate is clean and
proven; infer is clean in shape, lint and tests but 97.5% covered and waits for the worker on the runtime
(#186–#189) and its proof (#195); model and encode still owe mutation proof and attack (#190, #195).

**By step of section 6.** Estimates, not measurements.

| Step | Done | Left |
|---|---|---|
| 1. Server and interface | 🟡 92% | Serve in the ratchet (#265); the defects of section 5; proofs |
| 2. Tests and gate | 🟡 75% | encode and infer to clean; proofs of store, sync, search, engine, serve, cli; attacks; the proof steps in the bar |
| 3. Runtime | 🟡 35% | ONNX Runtime is pinned and bound, sift writes ONNX graphs, and the package format is built; the routes, the packer, the worker on sessions, the feed |
| 4. Ranking | 🟡 45% | The model through the runtime; the stage is tested on a fake ranker |
| 5. A build that finishes | 🟡 60% | Its numbers at size |
| 6. A search that scales | ❌ 5% | Everything but the block size |
| 7. Documents | ❌ 0% | Everything |
| 8. The reference knowledge base | ❌ 0% | The run |
| 9. Hardening | 🟡 30% | Section 5 |

## 2. Proven, and not

| What | How it was checked |
|---|---|
| core, proto, sched, store, index, sync, search (10,200 lines) | 554 tests in one program per crate, on fakes for clock, files, model and ranker, all passing; every line run; hostile input drawn from a fixed seed for queries, filters, markup, wire bytes, frames, store files, segments and records |
| engine, serve, cli (4,300 lines) | 220 tests: the engine on fakes, the doors over the loopback, the real program against temporary homes; hostile configuration, requests and MCP lines from a fixed seed; all but eight lines run |
| Word search | Equal to a reference scorer that scores every passage |
| Vectors with a fake model | Attached in parts, kept by passage key, carried through merges, refused for another model or width |
| A publish and a merge killed at any write | The last state stays whole and the next sync completes it |
| A store file swapped for another of its kind (D4) | Refused as damaged for text, words, vectors, dead rows and catalog layers; each of the five checks removed in turn and seen to fail a test |
| A store file damaged at any byte, or gone (D5) | The store opens or the search goes on without what the file held, the answer says so, and after at most two syncs every document is found again and the mark is gone; a healing sync killed at any write is finished by the next; a file lost while a healing sync runs leaves the mark for the next |
| The gate tool | 232 tests; mutated whole before this week's additions; reviewed by two adversarial agents |
| Engine start, the doors, the calls, a remote collection, MCP, the HTTP limits | By hand on small fictional folders, last on 2026-12-19 |
| Merges during a sync | By hand: 320,000 fictional records in 2.3 s with one merge of eight segments |
| Not exercised | A real model (embedding, ranking, the idle release); anything at size [M 12] |

## 3. Falls short

In the order of what it costs the requirements.

| | What | Measured or read in the code | Needs |
|---|---|---|---|
| 1 | The model worker is under no test on the runtime, and infer is 97.5% covered and not yet in the ratchet | Section 1 | Step 3, #186–#189 |
| 2 | A first build at size is unproven: merges during a sync, streaming and reads by range ran on 320,000 records only | 4,100 segments at 135 million passages was the state before [M 8] | Step 5 |
| 3 | The model runs at a quarter of what the GPU allows | 95,000 against 346,000-354,000 tokens/s on real text [M 6] | [engine.md](engine.md) 4 |
| 4 | A search does work per row: every sign bit is scanned, 1,600 candidates per vector file are ranked by codes read one at a time, the filter is rebuilt per phrasing, whole word lists are read | 17 GB of sign bits [M 9]; fast only on small collections [M 7] | [storage.md](storage.md) 2, second table |
| 5 | Only Markdown, text and JSON Lines are read | | [documents.md](documents.md) |
| 6 | The ranking stage has not run with its model: Horizon multilingual-reranker-base is chosen [M 13], but no ranking model has run through the engine | [M 13] | The runtime of [engine.md](engine.md) 4 |
| 7 | The store is as large as its sources | 360 GB for 190 GB [M 9] | [storage.md](storage.md) 2 |
| 8 | A sync feeds the model at 75-80% of its speed and runs words before meaning | [M 7] | [engine.md](engine.md) 2, 3 |
| 9 | The tool definitions hold 4,874 characters, about 1,200 tokens at four characters a token (not counted with a tokenizer): above the target of 1,000 | Read from `tools/list` | Shorter descriptions, weighed in the agent test (O1) |
| 10 | Doors and workers speak plain HTTP and TCP with one token for everything | | R10 |
| 11 | A source cannot be pointed elsewhere without erasing the store; skipped files are counted, not named | | [scope.md](scope.md) 1, the maintainer |
| 12 | `OR` is read as nothing; quoted text is checked in at most 20,000 passages a segment; words count for a phrasing's first 64 | | O3 |
| 13 | A sync holds 16 bytes in memory per path listed; `added` counts documents and `unchanged` counts files | Read in the code; seen in a run | Hardening |

## 4. Decisions

D1 to D8 were decided by the owner on 2026-12-19 as the reviewer proposed, D9 to D12 the same day; the last
column says how far each is.

| | Decision | Proposed or decided | State |
|---|---|---|---|
| D1 | How TensorRT is bound. Three tests ran [M 6]. ONNX Runtime 1.32 runs an engine that TensorRT's own builder made at 346,000-354,000 tokens/s with equal vectors, the speed of TensorRT alone and over the 344,000 wanted. It cannot build that engine itself on TensorRT 10 until a correction merged upstream is released. NVIDIA's TensorRT RTX provider builds its own and reaches 270,000-281,000 | Decided: the `ort` crate (2.0.0-rc.15 of 2026-10-19, a release candidate) with TensorRT's provider, which runs the engine kept beside the model's package. Where no such engine lies, the worker uses the RTX provider at four fifths of the speed. Until the release, an engine for full speed is built once per machine by the packer through TensorRT's own command-line builder (D9); after it, ONNX Runtime builds the engine itself and that command goes. No own binding, no `unsafe`, no ONNX Runtime built from source | 🟡 The route is measured from Python and from Rust (360,000 tokens/s, no `unsafe`); the worker is next, then steps 3 and 4. With it go, on the owner's word of 2026-12-19, the forward passes in `infer` (840 lines), the tensor library with four of the nine crates `deny.toml` allows twice and both licence exceptions, and reading a model's published folder |
| D2 | The places that drop an error or wait without a deadline | Listed with their reasons: last words to the error stream, a drop behind a close that passes its error on, a drain with a deadline of its own, the door going on after a broken connection or a failed accept. The rest fixed in the code | ✅ Ten places in `xtask/src/allowed.rs`; a lost job says why; a parse carries its cause. The places in encode, infer and model follow with those crates |
| D3 | A mutant no test can tell from the original | Make it visible first (the pool's naps and its patience as values a test sets, a seam for starting threads, a crash mode in the fake files that loses what was not synced); list what remains with its reason and the function's hash | 🟡 The list exists (`xtask/src/excused.rs`, empty) and lapses when a function changes; the seam for starting threads is in. The pool's values and the crash mode are owed, and with them sched's eight and store's six survivors |
| D4 | A store file swapped for another's was read as its own | The manifest names each file by its length and its footer's checksum, and opening compares them | ✅ Manifest format 3 |
| D5 | A store that cannot be read | It heals: a search leaves out a damaged segment and says so in `partial`; the next sync derives its documents again; `status` names what was damaged and rebuilt; exit 0 whenever an answer was given | ✅ A segment, a vector file or the catalog is left out when the store is opened and whenever a search, a read or a sync meets the damage; the collection proves the file unusable first; the answer and the listing say so; the next sync heals. For every byte of a store: whole again after at most two syncs. Owed: a sync's report does not name the files it left out |
| D6 | The query's edges | Quotes make a value literal, an ordered comparison stays within one kind, front matter through a maintained YAML parser | 🟡 The filter is done. The YAML parser is a dependency to choose and audit |
| D7 | The third model family (BERT and XLM-RoBERTa) | Nothing now: it leaves with D1, since a package makes a family data | Waits for D1 |
| D8 | The gate's own open points | Lines stay the measure; `blake3` for the seal and ledger; the guard grows no further, a worker gets a worktree of its own; the hook names the sealed copy of the guard; the three lints stay off; the audit exemptions are read after D1 | 🟡 Done but for the hook in `.claude/settings.local.json`, a setting only the owner changes, and the exemptions |
| D9 | How a model becomes a package | A packer written in Rust, a command of the model worker's program, writes the graph from the published weights; no Python anywhere. The engine for full speed comes from TensorRT's own command-line builder | Decided 2026-12-19; not built (milestone 2) |
| D10 | How the gate gets ONNX Runtime | Microsoft's release 1.32.0, the CPU build, pinned by checksum as a tool | Decided 2026-12-19; not built (milestone 2) |
| D11 | Documents: the PDF library, the mail formats, who caps a worker's memory | The established C++ library as a pinned binary, loaded by the convert worker only; `.eml` and `.msg`; the module that starts processes moves with its one `unsafe` block into a crate of its own | Decided 2026-12-19; not built (milestone 6) |
| D12 | Where the work is tracked and checked | The public branch v4 of the sift repository on GitHub and its issues; a finished issue lands by a pull request that the reviewer merges once the bar has passed. No CI for the time being | Decided 2026-12-19; in force |

## 5. Owed

What is owed is the open issues of the project's repository on GitHub, one per change, in milestones named after
the steps of section 6: each says where the code lies, what changes, which tests come first and when it is done.
A defect found on the way becomes an issue there. This file keeps progress, proof and decisions.

No issues exist for the time being for step 8, for a release and for the optional parts, on the owner's word of
2026-12-19. Seen and not reproduced, kept here until one of them returns: gate timeouts while other heavy jobs
ran; the dependency check failing once at a commit and passing at the next.

## 6. Order of work

| Step | Delivers | State | Done when |
|---|---|---|---|
| 1. Server and interface | The engine started by the first call; the model off the GPU when idle; the additions of [interface.md](interface.md) 1 | Built; tests owed | A second caller finds the model loaded; a survey of 40 hits fits 4,000 characters; the GPU's memory is free five minutes after the last call |
| 2. Tests and gate | Every crate through the gate: shape, lint, one test program, every line, hostile input, mutation, attack | The gate is fortified, reviewed and mutated. Seven crates and the gate tool are in the ratchet; engine, serve and cli are clean but for eight lines; encode, infer, model and the test kit are not begun; proofs and attacks are owed from sched upward | The gate is green |
| 3. Runtime | TensorRT in the worker for the embedding and the ranking model; the package tool; the feed | The binding is measured [M 6]; D1 | A sync on real text reaches 344,000 tokens/s; every vector within cosine .9999 of the package's reference outputs; the model's tokens/s on a CPU on record |
| 4. Ranking | The ranking stage after fusion, with Horizon multilingual-reranker-base at 20 passages a phrasing [M 13] | Stage built; the model waits for the runtime | Fused nDCG@10 on the 12 sets rises as the screen measured, inside the time it measured |
| 5. A build that finishes | [storage.md](storage.md) 2, first table | Built; unproven at size | The numbers of that table; a sync of 10 million public abstracts ends with under 64 segments and under 4 GB of memory besides the cache |
| 6. A search that scales | [storage.md](storage.md) 2, second table: vectors, words, text, fields. The cluster test may start at once on vectors made in the harness | Not built, but for blocks of 64 KiB | The numbers of that table |
| 7. Documents | [documents.md](documents.md) 4: office files, mail and PDF text first, then pages in addresses, then the model screen and the reading model on TensorRT | Not built | A folder of mixed office files is found and cited by page; scans at a measured number of pages a second |
| 8. The reference knowledge base | A full sync and search at 135 million passages, on the owner's word: it reads 190 GB and writes about 270 GB | Not run | R3 and R4 hold as measured numbers; `status` names every file left out and why |
| 9. Hardening | Section 5; rows 11 and 13 of section 3 | Begun with the cleaned crates | Mutation and attack on record for every function |
| 10. Optional parts | O1 first, each by its test | | |
