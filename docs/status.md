# Status

What exists on 2026-12-21 on the branch v4: how far each crate is against the gate, what is proven, and what is
still open. A crate stands ✅ only when its gate checks pass and no open issue touches it; **the project is not
done**: 37 open issues remain in 7 milestones (section 4).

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
area, including the cross-cutting ones listed at the end of section 4 and #235 (a project-wide read of every
saturating operation), so counts overlap and add up to more than 37. `Mutated ✅ proven` means every mutant was
either caught by a test or recorded in `xtask/src/excused.rs` as equal to the original with its reason and the
function's hash; an excuse lapses when the function changes. `🟡 proof older than code` means the last completed
mutation run predates functions changed by later fixes (attacks #176–#179, cleanup #190, #204): those changed
functions owe fresh proof when mutation testing resumes.

The ratchet (`RATCHET` in `xtask/src/ratchet.rs`) holds core, proto, start, sched, store, index, sync, search, model,
encode, infer, engine, serve, convert, cli, the test kit and the gate tool, every line run. The full gate is red until every crate is
clean and proven: model, encode and infer still owe mutation proof and attack (#195); the newer start crate owes
proof and attack too; cli owes two Unix-only functions; and the bar's proof steps (#180/#197) are open.

**By step.** The milestones on GitHub carry these names. States are estimates, not measurements.

| Step | Done when | Left |
|---|---|---|
| 1. Server and interface 🟡 | A second caller finds the model loaded; a survey of 40 hits fits 4,000 characters; the GPU's memory is free five minutes after the last call | Model on the runtime (#186–#194); real-model measurements; defects #225–#229 |
| 2. Tests and gate 🟡 | The gate is green | #180 bar proof steps; #195 proof/attack of model, infer, encode; #197 whole gate |
| 3. Runtime 🟡 | A sync on real text reaches 344,000 tokens/s; every vector within cosine .9999 of the package's reference outputs; the model's tokens/s on a CPU on record | #191 package measured through the worker; #193 feed; #194 parallel meaning (#186–#189 done) |
| 4. Ranking 🟡 | Fused nDCG@10 on the 12 sets rises as the screen measured, inside the time it measured | #198 ranking package; #199 ranked search with the model; #200 measurement; #281 publication |
| 5. A build that finishes 🟡 | The numbers of the first table of [storage.md](storage.md) 2; a sync of 10 million public abstracts ends with under 64 segments and under 4 GB of memory besides the cache | #203 ten-million measurement (#202 free space, #204 bounded sync memory done) |
| 6. A search that scales 🟡 | The numbers of the second table of [storage.md](storage.md) 2 | #205–#207 clusters, #212, #213 (#208–#211 done) |
| 7. Documents 🟡 | A folder of mixed office files is found and cited by page; scans at a measured number of pages a second | #217–#222, #224, #282, #283 (#214–#216, #223 done) |
| 8. The reference knowledge base ❌ | R3 and R4 hold as measured numbers; `status` names every file left out and why | The run; no issue yet |
| 9. Hardening 🟡 | Mutation and attack on record for every function | #232 (its nDCG check), #236, #237 remain |
| 10. Optional parts ❌ | Each by its test, O1 first | No issue yet |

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
| A store file swapped for another of its kind | Refused as damaged for text, words, vectors, dead rows and catalog layers; each of the five checks removed in turn and seen to fail a test |
| A store file damaged at any byte, or gone | The store opens or the search goes on without what the file held, the answer says so, and after at most two syncs every document is found again and the mark is gone; a healing sync killed at any write is finished by the next; a file lost while a healing sync runs leaves the mark for the next |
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

## 4. Open work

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
