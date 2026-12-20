# Status

What exists on 2026-12-20 on the branch v4: how far each crate is against the gate, what is proven, and what is
still open. A crate stands ✅ only when its gate checks pass and no open issue touches it; **the project is not
done**: 63 open issues remain in 7 milestone groups (section 5).

Marks: ✅ met · 🟡 partly, debt or open issue · ❌ missing · ⛔ waits for the owner · 🎯 needs GPU · 🧪 mutation or
attack proof · 📦 model package distribution or fetching.

## 1. Progress

18,136 lines of product code in thirteen crates, 1,745 in the test kit, 6,097 in the gate tool. What each area
does is described in the concept's own files; this section says how far each crate is from the gate of
[AGENTS.md](../AGENTS.md).

**By crate.** Six checks, each counted whole, half or not at all; Done is their share. Shape is the gate's
`structure` step (faults left), Lint the linter over product code and tests (findings left in product code),
Tests one test program that passes, Covered every line run by a test, Mutated and Attacked the ledger under
`proof/ledger`.

| Crate | Lines | Shape | Lint | Tests | Covered | Mutated | Attacked | Open | Gate | Standing |
|---|---|---|---|---|---|---|---|---|---|---|
| core | 1,676 | ✅ | ✅ | ✅ 151 | ✅ | ✅ proven | ✅ twice | 6 | 100% | 🟡 |
| proto | 247 | ✅ | ✅ | ✅ 29 | ✅ | 🟡 proof older than code (#176) | ✅ #176 | 1 | 92% | 🟡 |
| sched | 780 | ✅ | ✅ | ✅ 32 | ✅ | 🟡 proof older than code (#176) | ✅ #176 | 2 | 92% | 🟡 |
| store | 1,574 | ✅ | ✅ | ✅ 76 | ✅ | 🟡 proof older than code (#204; 1 equal listed) | ✅ #176 | 2 | 92% | 🟡 |
| index | 2,433 | ✅ | ✅ | ✅ 87 | ✅ | 🟡 proof older than code (#177; 5 equal listed) | ✅ #177 | 7 | 92% | 🟡 |
| sync | 1,784 | ✅ | ✅ | ✅ 118 | ✅ | 🟡 proof older than code (#204; 7 equal listed) | ✅ #177 | 5 | 92% | 🟡 |
| search | 2,089 | ✅ | ✅ | ✅ 182 | ✅ | 🟡 proof older than code (#178; 8 equal listed) | ✅ #178 | 9 | 92% | 🟡 |
| engine | 1,781 | ✅ | ✅ | ✅ 103 | ✅ | 🟡 proof older than code (#179) | ✅ #179 | 6 | 92% | 🟡 |
| serve | 2,009 | ✅ | ✅ | ✅ 106 | ✅ | 🟡 proof older than code (#179; 3 equal listed) | ✅ #179 | 4 | 92% | 🟡 |
| cli | 715 | ✅ | ✅ | ✅ 60 | ✅ | 🟡 Windows proof older than code (#179; 2 equal listed); 2 Unix-only owe | ✅ #179 | 3 | 92% | 🟡 |
| model | 1,535 | ✅ | ✅ | ✅ 123 | ✅ | ❌ | ❌ | 4 | 67% | 🟡 |
| encode | 576 | ✅ | ✅ | ✅ 30 | ✅ | ❌ | ❌ | 3 | 67% | 🟡 |
| infer | 1,495 | ✅ | ✅ | ✅ 63 | 🟡 97.57% of lines | ❌ | ❌ | 19 | 58% | 🟡 |
| test kit | 1,745 | ✅ | ✅ | ✅ 15 | | | | 0 | | ✅ |
| gate tool | 6,097 | ✅ | ✅ | ✅ 259 | ✅ | ✅ proven (6 equal listed) | 🟡 reviewed twice, the guard attacked | 4 | 92% | 🟡 |

`Gate` is the share of the six gate columns met (a half credit for 🟡). `Open` counts the open issues touching the
area, including the cross-cutting ones listed at the end of section 5 and #235 (a project-wide read of every
saturating operation), so counts overlap and add up to more than 63. `Mutated ✅ proven` means every mutant was
either caught by a test or recorded in `xtask/src/excused.rs` as equal to the original with its reason and the
function's hash; an excuse lapses when the function changes. `🟡 proof older than code` means the last completed
mutation run predates functions changed by later fixes (attacks #176–#179, cleanup #190, #204): those changed
functions owe fresh proof when mutation testing resumes.

The ratchet (`RATCHET` in `xtask/src/ratchet.rs`) holds core, proto, sched, store, index, sync, search, engine,
serve, cli, model, encode and the gate tool, every line run. The full gate is red until every crate is clean and
proven: infer is clean in shape, lint and tests but 97.5% covered and waits for the runtime worker (#186–#189) and
its proof (#195); model, encode and infer still owe mutation proof and attack; cli owes two Unix-only functions;
the audit exemptions (#196) and the bar's proof steps (#180/#197) are open.

**By step of section 6.** Estimates, not measurements.

| Step | State | Left |
|---|---|---|
| 1. Server and interface | 🟡 | Model on the runtime (#186–#194); real-model measurements; defects #225–#229 |
| 2. Tests and gate | 🟡 | #180 bar proof steps; #195 proof/attack of model, infer, encode; #196 audit exemptions; #197 whole gate; infer in ratchet at 100% |
| 3. Runtime | 🟡 | #187 packer; #188 16-bit graph and engine; #189 worker on sessions; #193 feed; #194 parallel meaning (#186 session done) |
| 4. Ranking | 🟡 | #198 ranking package; #199 ranked search with the model; #200 measurement; #281 publication |
| 5. A build that finishes | 🟡 | #202 free space; #203 ten-million measurement (#204 bounded sync memory done) |
| 6. A search that scales | ❌ | #205–#213 |
| 7. Documents | ❌ | #214–#224, #282, #283 |
| 8. The reference knowledge base | ❌ | The run; no issue yet |
| 9. Hardening | 🟡 | #225–#239, #248 |
| 10. Optional parts | ❌ | O1 first |

## 2. Proven, and not

| What | How it was checked |
|---|---|
| Gate checks of core, proto, sched, store, index, sync, search, engine, serve, cli, model, encode and the gate tool | Shape and lint clean, one test program each, 1,350 tests pass in the bar, every line run, all in the ratchet |
| Shape, lint and tests of infer | 63 tests pass; 97.57% of lines (GPU-only paths untested); not in the ratchet until #189 |
| Mutation proof | Last full runs, before later code changes in most crates: core and the gate tool stand proven; before #176–#179/#204, proto, sched, store (1 equal listed), index (5), sync (7), search (8), engine, serve (3), cli Windows (2 equal, 2 Unix-only owed); model, encode and infer are not adopted yet. Changed functions owe fresh proof when mutation resumes |
| Attack | Attested for proto, sched, store (#176), index and sync (#177), search (#178), engine, serve and cli (#179); core twice; the gate tool was reviewed twice and its guard attacked; model, encode and infer not attacked |
| Word search | Equal to a reference scorer that scores every passage |
| Vectors with a fake model | Attached in parts, kept by passage key, carried through merges, refused for another model or width |
| A publish and a merge killed at any write | The last state stays whole and the next sync completes it (merge property #201) |
| A store file swapped for another of its kind (D4) | Refused as damaged for text, words, vectors, dead rows and catalog layers; each of the five checks removed in turn and seen to fail a test |
| A store file damaged at any byte, or gone (D5) | The store opens or the search goes on without what the file held, the answer says so, and after at most two syncs every document is found again and the mark is gone; a healing sync killed at any write is finished by the next; a file lost while a healing sync runs leaves the mark for the next |
| The gate tool | 259 tests; proven by mutation with 6 equal survivors listed (#175); reviewed twice and its guard attacked |
| Engine start, the doors, the calls, a remote collection, MCP, the HTTP limits | By hand on small fictional folders, last on 2026-12-19 |
| Merges during a sync | By hand: 320,000 fictional records in 2.3 s with one merge of eight segments |
| Not exercised | A real model (embedding, ranking, the idle release); anything at size [M 12] |

## 3. Falls short

In the order of what it costs the requirements.

| | What | Measured or read in the code | Needs |
|---|---|---|---|
| 1 | The model worker is under no test on the runtime, and infer is 97.57% covered and not yet in the ratchet | Section 1 | Step 3, #187–#189 |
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
| D3 | A mutant no test can tell from the original | Make it visible first (the pool's naps and its patience as values a test sets, a seam for starting threads, a crash mode in the fake files that loses what was not synced); list what remains with its reason and the function's hash | ✅ The list in `xtask/src/excused.rs` holds 34 equal mutants: search 8, sync 7, the gate tool 6, index 5, store 3, serve 3, cli 2; each carries the function's hash and lapses when the function changes; a run passes only if exactly the listed ones survive |
| D4 | A store file swapped for another's was read as its own | The manifest names each file by its length and its footer's checksum, and opening compares them | ✅ Manifest format 3 |
| D5 | A store that cannot be read | It heals: a search leaves out a damaged segment and says so in `partial`; the next sync derives its documents again; `status` names what was damaged and rebuilt; exit 0 whenever an answer was given | ✅ A segment, a vector file or the catalog is left out when the store is opened and whenever a search, a read or a sync meets the damage; the collection proves the file unusable first; the answer and the listing say so; the next sync heals. For every byte of a store: whole again after at most two syncs. Owed: a sync's report does not name the files it left out |
| D6 | The query's edges | Quotes make a value literal, an ordered comparison stays within one kind, front matter through a maintained YAML parser | 🟡 The filter is done. The YAML parser is a dependency to choose and audit |
| D7 | The third model family (BERT and XLM-RoBERTa) | Nothing now: it leaves with D1, since a package makes a family data | Waits for D1 |
| D8 | The gate's own open points | Lines stay the measure; `blake3` for the seal and ledger; the guard grows no further, a worker gets a worktree of its own; the hook names the sealed copy of the guard; the three lints stay off; the audit exemptions are read after D1 | 🟡 Done but for the hook in `.claude/settings.local.json`, a setting only the owner changes, and the exemptions |
| D9 | How a model becomes a package | A packer written in Rust, a command of the model worker's program, writes the graph from the published weights; no Python anywhere. The engine for full speed comes from TensorRT's own command-line builder | Decided 2026-12-19; not built (milestone 2) |
| D10 | How the gate gets ONNX Runtime | Microsoft's release 1.32.0, the CPU build, pinned by checksum as a tool | Decided 2026-12-19; not built (milestone 2) |
| D11 | Documents: the PDF library, the mail formats, who caps a worker's memory | The established C++ library as a pinned binary, loaded by the convert worker only; `.eml` and `.msg`; the module that starts processes moves with its one `unsafe` block into a crate of its own | Decided 2026-12-19; not built (milestone 6) |
| D12 | Where the work is tracked and checked | The public branch v4 of the sift repository on GitHub and its issues; a finished issue lands by a pull request that the reviewer merges once the bar has passed. No CI for the time being | Decided 2026-12-19; in force |

## 5. Open work

63 open issues on 2026-12-20, grouped by milestone; the crate table counts the issues tagged to each area, plus
the cross-cutting ones noted below. A crate stands ✅ only when its gate checks pass and no open issue touches it.

Markers: ⛔ waits for the owner · 🎯 needs a GPU · 🧪 mutation or attack proof · 📦 model package distribution.

### Milestone 1 Tests and gate — 1 open

- #180 M1.20 gate: proof is owed at the bar, and faults carry their package 🧪

### Milestone 2 Runtime — 18 open

- #187 M2.06 infer: the packer writes a 32-bit package from a published model 📦
- #188 M2.07 infer: the packer's 16-bit graph and the engine for full speed ⛔ 🎯
- #189 M2.08 infer: the worker runs on sessions, and the forward passes and the tensor library leave
- #191 M2.10 The embedding package for voyage-4-nano is built, admitted and measured 🎯
- #192 M2.11 The worker with a real model: idle release, loading again, speed on a CPU 🎯
- #193 M2.12 The feed: bulk batches of 25 ms from a timing table, and a GPU that stays busy 🎯
- #194 M2.13 A sync encodes while it still indexes words 🎯
- #195 M2.14 Proof and attack: model, infer and encode 🧪
- #196 M2.15 The audit exemptions are read again
- #197 M2.16 The whole gate passes
- #273 M2.17 Decided: sift provides its models as packages on Hugging Face; each model's licence is read before it is published ⛔ 📦
- #274 M2.18 model: a list of the packages sift provides, each pinned by its hash
- #275 M2.19 A package is fetched by name: downloaded, checked against its hash, placed whole ⛔ 📦
- #276 M2.20 The embedding package is published and fetched by its name ⛔ 🎯 📦
- #277 M2.21 Experiment: what a prebuilt engine is tied to, and what a portable one costs ⛔ 🎯
- #278 M2.22 The first load on a GPU says what it does, and a matching engine comes with its package 🎯
- #279 M2.23 Experiment and decision: the GPU libraries reach a user's machine without a build ⛔ 🎯
- #280 M2.24 A remote worker runs every model: it fetches its own package and serves each route ⛔ 🎯 📦

### Milestone 3 Ranking — 4 open

- #198 M3.01 The ranking package: Horizon multilingual-reranker-base 🎯
- #199 M3.02 A search is ranked by the model, inside its deadline 🎯
- #200 M3.03 Measured: what ranking gains and costs through the engine 🎯
- #281 M3.04 The ranking package is published and fetched by its name ⛔ 🎯 📦

### Milestone 4 A build that finishes — 2 open

- #202 M4.02 A merge checks free space before it writes ⛔
- #203 M4.03 Measured: a first build of ten million public abstracts ⛔ 🎯

### Milestone 5 A search that scales — 9 open

- #205 M5.01 Experiment: clusters per segment on ten million real vectors 🎯
- #206 M5.02 index: a vector file with clusters, written at build and at merge
- #207 M5.03 search: vectors found through clusters within one budget
- #208 M5.04 search: words are gathered without work per row
- #209 M5.05 Experiment and decision: text compressed across documents ⛔
- #210 M5.06 index: text in compressed frames
- #211 M5.07 index: fields in typed columns
- #212 M5.08 Measured: bytes read per search, by section
- #213 M5.09 A collection chooses its dimensions, and a second model is derived beside the serving one

### Milestone 6 Documents — 13 open

- #214 M6.01 A crate of its own starts processes, with a memory cap
- #215 M6.02 The convert worker: a process that turns bytes into blocks
- #216 M6.03 A block keeps its page, and an address can name one
- #217 M6.04 Read Word and PowerPoint files ⛔
- #218 M6.05 Read Excel files
- #219 M6.06 Read the text of PDF files ⛔
- #220 M6.07 Read mail ⛔
- #221 M6.08 Experiment: the screen for the reading model 🎯
- #222 M6.09 The reading model in the model worker 🎯
- #223 M6.10 What a model read is marked as such
- #224 M6.11 Scans end to end 🎯
- #282 M6.12 Pictures, charts and tables on pages that hold text are read by the model 🎯
- #283 M6.13 The reading model is set by name, published as a package, and runs on a remote worker ⛔ 🎯 📦

### Milestone 8 Hardening — 16 open

- #225 M8.01 engine: a home that lost its configuration never has its stores erased
- #226 M8.02 engine: stores that cannot serve are told plainly
- #227 M8.03 search: answers that mislead
- #228 M8.04 read: addresses that are refused wrongly
- #229 M8.05 A collection's source can be pointed elsewhere
- #230 M8.06 Front matter is read by a maintained YAML parser ⛔
- #231 M8.07 Record files: numbers, nested values and other encodings are not lost silently
- #232 M8.08 core: a run of headings is bounded, and every line lies in exactly one passage
- #233 M8.09 sched: a dropped pool leaves no thread behind
- #234 M8.10 store: a publish is durable on Windows, and a damaged newest manifest does not hide later ones
- #235 M8.11 Every saturating operation is read once
- #236 M8.12 A door on a network speaks TLS ⛔
- #237 M8.13 Tokens name what they reach and can be withdrawn
- #238 M8.14 The tool definitions fit 1,000 tokens, and a sync counts one kind of thing
- #239 M8.15 Every cache and queue has a bound, by check
- #248 M8.17 A filter value whose invisible mark stands before a space misses on the slow path

Cross-cutting issues without an area label are counted where they land: #200 search+infer, #203 sync, #205
index+search, #209 index, #212 search, #221 infer, #224 infer, #235 every crate.

No issues exist yet for step 8 (the reference knowledge base), for a release and for the optional parts, on the
owner's word of 2026-12-19. Seen and not reproduced, kept here until one of them returns: gate timeouts while
other heavy jobs ran; the dependency check failing once at a commit and passing at the next.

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
