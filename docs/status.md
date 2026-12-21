# Status

What exists on 2026-12-21 on the branch v4: how far each crate is against the gate, what is proven, and what is
still open. A crate stands ✅ only when its gate checks pass and no open issue touches it; **the project is not
done**: 37 open issues remain in 7 milestones (section 5).

Marks: ✅ met · 🟡 partly, debt or open issue · ❌ missing · ⛔ waits for the owner · 🎯 needs GPU · 🧪 mutation or
attack proof · 📦 model package distribution or fetching.

## 1. Progress

25,018 lines of product code in fifteen crates, 2,096 in the test kit, 7,058 in the gate tool. What each area
does is described in the concept's own files; this section says how far each crate is from the gate of
[AGENTS.md](../AGENTS.md).

**By crate.** Six checks, each counted whole, half or not at all; Done is their share. Shape is the gate's
`structure` step (faults left), Lint the linter over product code and tests (findings left in product code),
Tests one test program that passes, Covered every line run by a test, Mutated and Attacked the ledger under
`proof/ledger`.

| Crate | Lines | Shape | Lint | Tests | Covered | Mutated | Attacked | Open | Gate | Standing |
|---|---|---|---|---|---|---|---|---|---|---|
| core | 2,189 | ✅ | ✅ | ✅ 173 | ✅ | 🟡 proof older than code (#227) | ✅ twice | 1 | 92% | 🟡 |
| proto | 375 | ✅ | ✅ | ✅ 30 | ✅ | 🟡 proof older than code (#176) | ✅ #176 | 0 | 92% | 🟡 |
| start | 336 | ✅ | ✅ | ✅ 8 | ✅ | ❌ | ❌ | 0 | 67% | 🟡 |
| sched | 818 | ✅ | ✅ | ✅ 35 | ✅ | 🟡 proof older than code (#176) | ✅ #176 | 0 | 92% | 🟡 |
| store | 1,689 | ✅ | ✅ | ✅ 81 | ✅ | 🟡 proof older than code (#204; 1 equal listed) | ✅ #176 | 0 | 92% | 🟡 |
| index | 3,847 | ✅ | ✅ | ✅ 132 | ✅ | 🟡 proof older than code (#177; 5 equal listed) | ✅ #177 | 2 | 92% | 🟡 |
| sync | 2,138 | ✅ | ✅ | ✅ 137 | ✅ | 🟡 proof older than code (#204; 5 equal listed) | ✅ #177 | 4 | 92% | 🟡 |
| search | 2,538 | ✅ | ✅ | ✅ 211 | ✅ | 🟡 proof older than code (#178; 8 equal listed) | ✅ #178 | 6 | 92% | 🟡 |
| engine | 2,023 | ✅ | ✅ | ✅ 120 | ✅ | 🟡 proof older than code (#179) | ✅ #179 | 2 | 92% | 🟡 |
| serve | 2,083 | ✅ | ✅ | ✅ 108 | ✅ | 🟡 proof older than code (#179; 3 equal listed) | ✅ #179 | 3 | 92% | 🟡 |
| cli | 672 | ✅ | ✅ | ✅ 70 | ✅ | 🟡 Windows proof older than code (#179); 2 Unix-only owe | ✅ #179 | 2 | 92% | 🟡 |
| model | 1,948 | ✅ | ✅ | ✅ 137 | ✅ | ❌ | ❌ | 2 | 67% | 🟡 |
| encode | 656 | ✅ | ✅ | ✅ 33 | ✅ | ❌ | ❌ | 2 | 67% | 🟡 |
| infer | 3,180 | ✅ | ✅ | ✅ 94 | ✅ | ❌ | ❌ | 15 | 67% | 🟡 |
| test kit | 2,096 | ✅ | ✅ | ✅ 25 | ✅ | ❌ | ❌ | 0 | 67% | 🟡 |
| convert | 526 | ✅ | ✅ | ✅ 28 | ✅ | ❌ | ❌ | 5 | 67% | 🟡 |
| gate tool | 7,058 | ✅ | ✅ | ✅ 273 | ✅ | 🟡 proof older than code (#239; 6 equal listed) | 🟡 reviewed twice, the guard attacked | 2 | 92% | 🟡 |

`Gate` is the share of the six gate columns met (a half credit for 🟡). `Open` counts the open issues touching the
area, including the cross-cutting ones listed at the end of section 5 and #235 (a project-wide read of every
saturating operation), so counts overlap and add up to more than 37. `Mutated ✅ proven` means every mutant was
either caught by a test or recorded in `xtask/src/excused.rs` as equal to the original with its reason and the
function's hash; an excuse lapses when the function changes. `🟡 proof older than code` means the last completed
mutation run predates functions changed by later fixes (attacks #176–#179, cleanup #190, #204): those changed
functions owe fresh proof when mutation testing resumes.

The ratchet (`RATCHET` in `xtask/src/ratchet.rs`) holds core, proto, start, sched, store, index, sync, search, model,
encode, infer, engine, serve, convert, cli, the test kit and the gate tool, every line run. The full gate is red until every crate is
clean and proven: model, encode and infer still owe mutation proof and attack (#195); the newer start crate owes
proof and attack too; cli owes two Unix-only functions; and the bar's proof steps (#180/#197) are open.

**By step of section 6.** Estimates, not measurements.

| Step | State | Left |
|---|---|---|
| 1. Server and interface | 🟡 | Model on the runtime (#186–#194); real-model measurements; defects #225–#229 |
| 2. Tests and gate | 🟡 | #180 bar proof steps; #195 proof/attack of model, infer, encode; #197 whole gate |
| 3. Runtime | 🟡 | #191 package measured through the worker; #193 feed; #194 parallel meaning (#186–#189 done) |
| 4. Ranking | 🟡 | #198 ranking package; #199 ranked search with the model; #200 measurement; #281 publication |
| 5. A build that finishes | 🟡 | #203 ten-million measurement (#202 free space, #204 bounded sync memory done) |
| 6. A search that scales | 🟡 | #205–#207 clusters, #212, #213 (#208–#211 done) |
| 7. Documents | 🟡 | #217–#222, #224, #282, #283 (#214–#216, #223 done) |
| 8. The reference knowledge base | ❌ | The run; no issue yet |
| 9. Hardening | 🟡 | #232 (its nDCG check), #236, #237 remain |
| 10. Optional parts | ❌ | O1 first |

## 2. Proven, and not

| What | How it was checked |
|---|---|
| Gate checks of every product crate and the gate tool | Shape and lint clean, one test program each, 1,695 tests pass, every line run, all in the ratchet |
| Shape, lint, tests and lines of infer | 94 tests pass; every line runs; in the ratchet; mutation proof and attack owed (#195) |
| Mutation proof | Last full runs, before later code changes in most crates: core and the gate tool stand proven; before #176–#179/#204, proto, sched, store (1 equal listed), index (5), sync (7), search (8), engine, serve (3), cli Windows (2 equal, 2 Unix-only owed); model, encode and infer are not adopted yet. Changed functions owe fresh proof when mutation resumes |
| Attack | Attested for proto, sched, store (#176), index and sync (#177), search (#178), engine, serve and cli (#179); core twice; the gate tool was reviewed twice and its guard attacked; model, encode and infer not attacked |
| Word search | Equal to a reference scorer that scores every passage |
| Vectors with a fake model | Attached in parts, kept by passage key, carried through merges, refused for another model or width |
| A publish and a merge killed at any write | The last state stays whole and the next sync completes it (merge property #201) |
| A store file swapped for another of its kind (D4) | Refused as damaged for text, words, vectors, dead rows and catalog layers; each of the five checks removed in turn and seen to fail a test |
| A store file damaged at any byte, or gone (D5) | The store opens or the search goes on without what the file held, the answer says so, and after at most two syncs every document is found again and the mark is gone; a healing sync killed at any write is finished by the next; a file lost while a healing sync runs leaves the mark for the next |
| The gate tool | 273 tests; proven by mutation with 6 equal survivors listed (#175), newer bounds rule awaiting proof; reviewed twice and its guard attacked |
| Engine start, the doors, the calls, a remote collection, MCP, the HTTP limits | By hand on small fictional folders, last on 2026-12-19 |
| Merges during a sync | By hand: 320,000 fictional records in 2.3 s with one merge of eight segments |
| Not exercised | A real model (embedding, ranking, the idle release); anything at size [M 12] |

## 3. Falls short

In the order of what it costs the requirements.

| | What | Measured or read in the code | Needs |
|---|---|---|---|
| 1 | The model worker runs on sessions, but no real model has run through it, and model, encode and infer still owe mutation proof and attack | Section 1 | Step 3, #191–#195 |
| 2 | A first build at size is unproven: merges during a sync, streaming and reads by range ran on 320,000 records only | 4,100 segments at 135 million passages was the state before [M 8] | Step 5 |
| 3 | The model runs at a quarter of what the GPU allows | 95,000 against 346,000-354,000 tokens/s on real text [M 6] | [engine.md](engine.md) 4 |
| 4 | A search does work per row: every sign bit is scanned, 1,600 candidates per vector file are ranked by codes read one at a time, the filter is rebuilt per phrasing, whole word lists are read | 17 GB of sign bits [M 9]; fast only on small collections [M 7] | [storage.md](storage.md) 2, second table |
| 5 | Only Markdown, text and JSON Lines are read: the convert worker exists, its parsers do not | #217–#220 | [documents.md](documents.md) |
| 6 | The ranking stage has not run with its model: Horizon multilingual-reranker-base is chosen [M 13], but no ranking model has run through the engine | [M 13] | The runtime of [engine.md](engine.md) 4 |
| 7 | The store is as large as its sources | 360 GB for 190 GB [M 9] | [storage.md](storage.md) 2 |
| 8 | A sync feeds the model at 75-80% of its speed and runs words before meaning | [M 7] | [engine.md](engine.md) 2, 3 |
| 9 | Doors and workers speak plain HTTP and TCP with one token for everything | Token schema lands after TLS #236 | R10, #237 |
| 10 | Sources can now be moved and skipped files are named per sync; loss still lacks a CLI rollback story beyond backup copies | `sift move`, bounded skipped/lost lists (#226, #229) | [scope.md](scope.md) 1 |
| 11 | `OR` is read as nothing; quoted text is checked in at most 20,000 passages a segment; words count for a phrasing's first 64 | | O3 |

## 4. Decisions

D1 to D8 were decided by the owner on 2026-12-19 as the reviewer proposed, D9 to D12 the same day; the last
column says how far each is.

| | Decision | Proposed or decided | State |
|---|---|---|---|
| D1 | How TensorRT is bound. Three tests ran [M 6]. ONNX Runtime 1.32 runs an engine that TensorRT's own builder made at 346,000-354,000 tokens/s with equal vectors, the speed of TensorRT alone and over the 344,000 wanted. It cannot build that engine itself on TensorRT 10 until a correction merged upstream is released. NVIDIA's TensorRT RTX provider builds its own and reaches 270,000-281,000 | Decided: the `ort` crate (2.0.0-rc.15 of 2026-10-19, a release candidate) with TensorRT's provider, which runs the engine kept beside the model's package. Where no such engine lies, the worker uses the RTX provider at four fifths of the speed. Until the release, an engine for full speed is built once per machine by the packer through TensorRT's own command-line builder (D9); after it, ONNX Runtime builds the engine itself and that command goes. No own binding, no `unsafe`, no ONNX Runtime built from source | 🟡 The route is measured from Python and from Rust (360,000 tokens/s, no `unsafe`); the worker is next, then steps 3 and 4. With it go, on the owner's word of 2026-12-19, the forward passes in `infer` (840 lines), the tensor library with four of the nine crates `deny.toml` allows twice and both licence exceptions, and reading a model's published folder |
| D2 | The places that drop an error or wait without a deadline | Listed with their reasons: last words to the error stream, a drop behind a close that passes its error on, a drain with a deadline of its own, the door going on after a broken connection or a failed accept. The rest fixed in the code | ✅ Ten places in `xtask/src/allowed.rs`; a lost job says why; a parse carries its cause. The places in encode, infer and model follow with those crates |
| D3 | A mutant no test can tell from the original | Make it visible first (the pool's naps and its patience as values a test sets, a seam for starting threads, a crash mode in the fake files that loses what was not synced); list what remains with its reason and the function's hash | ✅ The list in `xtask/src/excused.rs` holds 34 equal mutants: search 8, sync 7, the gate tool 6, index 5, store 3, serve 3, cli 2; each carries the function's hash and lapses when the function changes; a run passes only if exactly the listed ones survive |
| D4 | A store file swapped for another's was read as its own | The manifest names each file by its length and its footer's checksum, and opening compares them | ✅ Manifest format 6; one format until the first release, older ones are refused (#309) |
| D5 | A store that cannot be read | It heals: a search leaves out a damaged segment and says so in `partial`; the next sync derives its documents again; `status` names what was damaged and rebuilt; exit 0 whenever an answer was given | ✅ A segment, a vector file or the catalog is left out when the store is opened and whenever a search, a read or a sync meets the damage; the collection proves the file unusable first; the answer and the listing say so; the next sync heals. For every byte of a store: whole again after at most two syncs; the sync report and status name unusable store files and skipped source files up to a bound (#226) |
| D6 | The query's edges | Quotes make a value literal, an ordered comparison stays within one kind, front matter through a maintained YAML parser | ✅ The filter is done; front matter is read by saphyr-parser (#230) |
| D7 | The third model family (BERT and XLM-RoBERTa) | Nothing now: it leaves with D1, since a package makes a family data | Waits for D1 |
| D8 | The gate's own open points | Lines stay the measure; `blake3` for the seal and ledger; the guard grows no further, a worker gets a worktree of its own; the hook names the sealed copy of the guard; the three lints stay off; the audit exemptions are read after D1 | 🟡 Done but for the hook in `.claude/settings.local.json`, a setting only the owner changes, and the exemptions |
| D9 | How a model becomes a package | A packer written in Rust, a command of the model worker's program, writes the graph from the published weights; no Python anywhere. The engine for full speed comes from TensorRT's own command-line builder | 🟡 The packer writes both graphs and the engine command runs the builder (#187, #188); measured with #191 |
| D10 | How the gate gets ONNX Runtime | Microsoft's release 1.32.0, the CPU build, pinned by checksum as a tool | ✅ Pinned in `xtask/src/tools.rs` (#182) |
| D11 | Documents: the PDF library, the mail formats, who caps a worker's memory | The established C++ library as a pinned binary, loaded by the convert worker only; `.eml` and `.msg`; the module that starts processes moves with its one `unsafe` block into a crate of its own | 🟡 The start crate and the convert worker are built (#214, #215); the crates for office files, PDF and mail are approved; parsers #217–#220 |
| D12 | Where the work is tracked and checked | The public branch v4 of the sift repository on GitHub and its issues; a finished issue lands by a pull request that the reviewer merges once the bar has passed. No CI for the time being | Decided 2026-12-19; in force |

The owner's decisions of 2026-12-20 (models as packages, the GPU-bound build on the user's machine, one store format,
approved crates) are on record in [AGENTS.md](../AGENTS.md).

## 5. Open work

37 open issues on 2026-12-21. The issues on GitHub are the list; this table only counts them.

| Milestone | Open | Of these waiting for the owner | Needing a GPU |
|---|---|---|---|
| 1 Tests and gate | 2 | 0 | 0 |
| 2 Runtime | 13 | 4 | 9 |
| 3 Ranking | 4 | 1 | 4 |
| 4 A build that finishes | 1 | 0 | 1 |
| 5 A search that scales | 5 | 0 | 1 |
| 6 Documents | 9 | 1 | 5 |
| 8 Hardening | 3 | 0 | 0 |

Cross-cutting issues without an area label are counted where they land: #200 search+infer, #203 sync, #205
index+search, #212 search, #221 infer, #224 infer.

No issues exist yet for step 8 (the reference knowledge base), for a release and for the optional parts, on the
owner's word of 2026-12-19. Seen and not reproduced, kept here until one of them returns: the dependency check
failing once at a commit and passing at the next; stray sift-model worker processes from tests holding the coverage
binary until killed.

## 6. Order of work

| Step | Delivers | State | Done when |
|---|---|---|---|
| 1. Server and interface | The engine started by the first call; the model off the GPU when idle; the additions of [interface.md](interface.md) 1 | Built; tests owed | A second caller finds the model loaded; a survey of 40 hits fits 4,000 characters; the GPU's memory is free five minutes after the last call |
| 2. Tests and gate | Every crate through the gate: shape, lint, one test program, every line, hostile input, mutation, attack | The gate is fortified, reviewed and mutated. Every product crate and the gate tool are in the ratchet at 100% lines; proofs and attacks are owed from sched upward and for model, encode and infer | The gate is green |
| 3. Runtime | TensorRT in the worker for the embedding and the ranking model; the package tool; the feed | The worker runs on sessions, the packer writes both graphs, the engine command exists (#186–#189); no real model measured through the worker yet | A sync on real text reaches 344,000 tokens/s; every vector within cosine .9999 of the package's reference outputs; the model's tokens/s on a CPU on record |
| 4. Ranking | The ranking stage after fusion, with Horizon multilingual-reranker-base at 20 passages a phrasing [M 13] | Stage built; the model waits for the runtime | Fused nDCG@10 on the 12 sets rises as the screen measured, inside the time it measured |
| 5. A build that finishes | [storage.md](storage.md) 2, first table | Built; unproven at size | The numbers of that table; a sync of 10 million public abstracts ends with under 64 segments and under 4 GB of memory besides the cache |
| 6. A search that scales | [storage.md](storage.md) 2, second table: vectors, words, text, fields. The cluster test may start at once on vectors made in the harness | Words by range, text in compressed frames and typed columns are built (#208–#211); clusters for vectors are not | The numbers of that table |
| 7. Documents | [documents.md](documents.md) 4: office files, mail and PDF text first, then pages in addresses, then the model screen and the reading model on TensorRT | The convert worker, pages in addresses and the mark are built (#214–#216, #223); no parser and no reading model yet | A folder of mixed office files is found and cited by page; scans at a measured number of pages a second |
| 8. The reference knowledge base | A full sync and search at 135 million passages, on the owner's word: it reads 190 GB and writes about 270 GB | Not run | R3 and R4 hold as measured numbers; `status` names every file left out and why |
| 9. Hardening | Section 5; row 10 of section 3 | Begun with the cleaned crates | Mutation and attack on record for every function |
| 10. Optional parts | O1 first, each by its test | | |
