# Status

The branch v4 on 2026-12-29: 28 issues open, 243 closed; 96,213 lines in twenty crates, 7,514 tests. Decisions:
[AGENTS.md](../AGENTS.md). Numbers: [evidence.md](evidence.md).

✅ met · 🟡 partly · ❌ not met or not begun · 🔧 feature · 🐞 defect · 📏 measurement · 🧪 proof · 🚧 gate · 👤 waits for the
owner · 🖥 needs the GPU

## Milestones

| | Milestone | Closed | Open | Done when | Today |
|---|---|---|---|---|---|
| 🟡 | 1 Tests and gate | 64 | 2 | The whole gate is green | The commit bar is green on every crate; mutation and attack are owed for what changed |
| 🟡 | 2 Runtime | 44 | 10 | A sync encodes 344,000 tokens a second | 377,695 tokens a second on a TensorRT engine; one agent a user and machine holds the models and a planner places them by what it measures; a first sync of 100,394 passages takes 57 s, as before the agent; the packages are public and the setup command fetches them by name; setup brings the libraries of the RTX route from their publisher; TensorRT becomes the one GPU route with the release of ONNX Runtime that holds the correction |
| ✅ | 3 Ranking | 5 | 0 | Fused nDCG@10 rises as screened | .7433 to .7679 at p95 91 ms; the package is public and fetched by name |
| 🟡 | 4 A build that finishes | 10 | 1 | Ten million abstracts: under 64 segments, under 4 GB | At most 48 live segments and 3.4 GiB with the model beside, on an idle GPU |
| 🟡 | 5 A search that scales | 12 | 3 | The search targets of [storage.md](storage.md) | Median 93 ms, p95 137 ms on 12.4 million passages; the vector step 28 ms against 15, accepted for now; scaling at four sizes owed |
| 🟡 | 6 Documents | 34 | 5 | Office files cited by page; scans at a measured rate | Word, Excel, PowerPoint, PDF text, mail, archives, notes, pictures as pages; scans and pictures are read by four models on TensorRT, set by one folder: a fast line pipeline, a reader for tables, charts and formulas, a describer for pictures; plain pages at 20 a second, small print at 4.6, maths at 3.6; the packages are not published yet |
| ❌ | 7 Reference knowledge base |  |  | 135 million passages built and measured | Last of all, by the owner's word; scaling is measured at four sizes first |
| 🟡 | 8 Hardening | 42 | 7 | Every function mutated and attacked | Store heals, tokens scoped, the door speaks TLS 1.3; ten crates reviewed before their mutation run and their findings mended or in work; four areas read whole twice before their mutation run; the remote worker's link speaks TLS 1.3 too |

## Bars

| | Bar | Target | Measured | Issue |
|---|---|---|---|---|
| ✅ | Tokens a second in a sync | 344,000 | 377,695 on the engine route (8.2 GB of GPU memory since its rows hold 4,096 tokens, 15.6 before, at the same speed in a sync); on the RTX provider 284,454 on fixed shapes and, in a sync, 1,070 to 1,280 passages a second since its batches keep to a ladder of sizes (270 before; 2.0 GB); 1,119 on the CPU | [#566](../../../issues/566) |
| ✅ | The model beside a sync | 96% of the worker alone | 96.0%; the largest search meanwhile 58.9 ms |  |
| ✅ | GPU memory after the last call | free within five minutes | free; words answer in 9 to 63 ms while the model loads |  |
| ✅ | Ranking, fused nDCG@10 on 12 sets | rises as screened | .7433 to .7679, 1,279 pairs a second |  |
| ✅ | Live segments, first sync of ten million abstracts | under 64 | 48 while the words come in with the model beside on an idle GPU, 22 after; 45 with words alone, 101 before the merges grew with the crowd | [#347](../../../issues/347) |
| ✅ | Engine memory in that sync | 4 GB besides the 512 MiB cache | 3.4 GiB at the peak with the model beside on an idle GPU, 2.0 at the median after the words; 2.8 with words alone (5.35 before) | [#347](../../../issues/347) |
| ✅ | Door and status on 12.4 million passages |  | 205 ms to the door, 159 ms for status |  |
| 🟡 | A search on 12.4 million passages | 16 to 32 words under 400 ms at p95; the vectors within 15 ms | median 93 ms, p95 137 ms over 300 questions; 16 to 32 words 118 and 147 ms; the vector step 28 ms, accepted for now | [#584](../../../issues/584) [#490](../../../issues/490) |
| 🟡 | Vectors by cluster, recall@200 | .953 | .952 on 3 million vectors; 12.4 million through the engine owed | [#584](../../../issues/584) |
| 🟡 | The last fold of a first sync | a small share of the sync | 7 minutes on one core before; 11 times as fast with 32 threads on one file, whole sync not timed | [#452](../../../issues/452) |
| 🟡 | Pages a second of the reading model | 10 on a GPU, end to end | through the engine on a quiet machine, sixteen pages a kind, three rounds: plain text 20.2, small print of about 290 lines 4.6, maths with four formulas and a chart 3.6; the four models load in 19 seconds | [#224](../../../issues/224) [#222](../../../issues/222) |
| ❌ | Proof | every function mutated and attacked | ten crates and the gate tool proven once; changed functions owe it again; search is read and mended for its run, six more crates are being read, the rest waits | [#197](../../../issues/197) [#195](../../../issues/195) [#599](../../../issues/599) |

## Open issues

### 1 Tests and gate

| Issue | | What | Where it stands |
|---|---|---|---|
| [#180](../../../issues/180) | 🚧 | gate: proof is owed at the bar, and faults carry their package | decided: the reading step of the bar comes after the pass of #195 |
| [#403](../../../issues/403) | 🚧 | A coverage run that stalled or lost measurements says so | a verdict that changes between runs of one tree is shown and in part mended (2026-12-27): two lines of the model worker were proven only by a thread that nobody waited for, and their test now waits; a door test that hung now and then came from a socket of Windows and is mended (2026-12-28); a coverage run still loses the measurements of processes that are ended; left: six more such threads of the model worker, four tests at their limit, then ten runs in a row |

### 2 Runtime

| Issue | | What | Where it stands |
|---|---|---|---|
| [#195](../../../issues/195) | 🧪 | Proof and attack: model, infer and encode | five crates never mutated or attacked; the gate tool went first (#721); owed here too: one mutant of its coverage step, its mends that were not attacked again, the side work of 27 December that landed without an adversary, a way for an attacker to run git in a scratch copy, which the guard refuses, and everything the rework of the model side wrote or changed: the new crates plan and agent are adopted with their proof owed |
| [#197](../../../issues/197) | 🚧 | The whole gate passes | owed by every function changed since its proof |
| [#277](../../../issues/277) | 📏👤🖥 | Experiment: the last step runs on the user's machine: what the project prepares for it, and how full speed is built there | waits for ONNX Runtime's release with its correction, merged there on 2026-11-17 |
| [#280](../../../issues/280) | 🔧🖥 | A remote worker runs every model: it fetches its own package and serves each route | with the agent a machine serves every model to another: `sift agent --listen` speaks TLS 1.3 with no plain option, fetches the packages it is asked for by their names and runs them on its own devices, and setup on the engine's machine brings only the recipe and the tokenizer of each package (2026-12-28); owed: a run between two machines on the GPU, and a lean way to bring the runtime to a machine that only serves (#732) |
| [#477](../../../issues/477) | 🐞 | The boundary to the GPU runtime: what the audit found | the audit's findings were gone through against the code: a failed session is never used again, an answer that is no number fails its page, an engine that is passed over is told (2026-12-27); a control sentence without a sound vector makes every agent load the model anew (2026-12-28); left: the timing table, the 16-bit graph and the runs on a GPU |
| [#498](../../../issues/498) | 📏 | The fast route on a Mac: Core ML through ONNX Runtime |  |
| [#501](../../../issues/501) | 👤 | The release avenues: archives, a wheel on PyPI, and what follows | holds the fetch of every package before a release (#522) and the JPEG decoder before ARM (#567) |
| [#562](../../../issues/562) | 🔧👤 | The setup command offers the GPU routes that fit the machine, a licence accepted by its name | setup asks first where the models run (this machine's GPU, its processor, or an agent on another machine), fetches only what the engine reads where an agent serves, and ends well with an agent that is not started yet or a model that waits for room (2026-12-28); left: the name of the CUDA runtime on Linux, a person's look at the board, TensorRT as the default (#277) |
| [#732](../../../issues/732) | 🐞 | What the rework of the model side left owed | what the rework of the model side left: first guesses of the planner, what a copy costs, a load that failed, the agent on Linux, signs of life across the doors, tests at their limit, and the measurements on other hardware |
| [#741](../../../issues/741) |  | A batch that is given up is left out, and the sync goes on |  |

### 3 Ranking and 4 A build that finishes

| Issue | | What | Where it stands |
|---|---|---|---|
| [#347](../../../issues/347) |  | Measured: peak build memory passes 4 GB besides the cache | 3.4 GiB at the peak with the model beside on an idle GPU (bar 4), 2.8 with words alone; at most 48 live segments (45 with words alone, 101 before the merges of #590); the worker's own memory on the mended RTX route is still to be read in that sync |

### 5 A search that scales

| Issue | | What | Where it stands |
|---|---|---|---|
| [#452](../../../issues/452) | 📏 | A first sync ends without a tail of folding its vector files | joins run while the model encodes and cells are clustered on idle threads; whole sync not timed |
| [#490](../../../issues/490) |  | Encoding a question takes a flat 34 ms whatever its length |  |
| [#584](../../../issues/584) | 📏🖥 | Scaling measured at four sizes and extrapolated to the reference knowledge base | holds what #205 and #489 left to measure; subsets of one million and a hundred thousand are cut |

### 6 Documents

| Issue | | What | Where it stands |
|---|---|---|---|
| [#222](../../../issues/222) | 🔧🖥 | The reading model in the model worker | the worker reads a page with four models: a layout network finds the regions, two small networks read text line by line, the reading model reads tables, charts and formulas side by side, the describing model the pictures; all on TensorRT engines, each proven at its load; through the engine on a quiet machine a plain page passes the bar twice over, small print and maths do not (#224); a region in which the reading model repeats itself is kept once, though it still runs to its bound of words |
| [#224](../../../issues/224) | 📏🖥 | Scans end to end | measured on a quiet machine: plain text 20.2 pages a second, small print 4.6, maths 3.6, and the share of each step; owed: the levers (more pages in flight, a page's own steps beside the models' turns, sight, a wider run of the recogniser), and from #221 the describing model's speed and the joined design's scores |
| [#282](../../../issues/282) | 🔧🖥 | Pictures, charts and tables on pages that hold text are read by the model | pictures are described by LightOnOCR-3-1B on the reader's seats and stand in the page by one rule, seen on the GPU; the bar's run is owed: a fact that stands only in a plot, found by a search |
| [#283](../../../issues/283) | 🔧👤🖥 | The reading model is set by name, published as a package, and runs on a remote worker | `sift reader FOLDER` sets the folder of the four packages, builds the engines it lacks and measures what the two large models hold, seen on the GPU; a worker on another machine over TLS notices a silent link within thirty seconds and is refused when it runs other packages; fetching by name waits for the packages' upload, and two real machines are owed |
| [#733](../../../issues/733) | 🔧 | A document enters the store once, when its pages are read | decided by the owner on 2026-12-27: a document with pages to read enters once, when every page is read; the agent, the planner and the calls it needs are built (#566) |

### 8 Hardening

| Issue | | What | Where it stands |
|---|---|---|---|
| [#538](../../../issues/538) | 🚧 | Tests that run for most of their time limit | more slow tests of convert, engine and infer are shortened or split and the merge-crash test no longer fails by chance (2026-12-27); left: the tests of infer that pack tiny models in each test process, the cli test that waits for the product's own patience, and one test of the page counts that proves less than its name says |
| [#599](../../../issues/599) | 🧪 | Whole crates read before their mutation run: what must be mended first | search, infer and convert read, mended and landed; store, sched, proto, sync, engine, encode and model read whole once more on 2026-12-25: eight majors, six of them in the reading of pages; infer, sync and model are read again before their mutants |
| [#730](../../../issues/730) | 🔧 | The documentation is overhauled for a release | the pages are kept in line with each change; the overhaul for a release comes when the code has settled, and describes how the planner arrives at its numbers |
| [#731](../../../issues/731) | 🧪 | The whole project is read once for its structure and its architecture | comes after the rework of the model side has landed: the folders, the roots of the crates and every decision of the architecture are read once more |
| [#742](../../../issues/742) |  | The seal passes over the app's lock file, and the guard tells the reviewer's edits from a sub-agent's |  |
| [#743](../../../issues/743) |  | The tests are read for what they prove: fakes held against the real thing, and the seams with the system crossed for real |  |
| [#744](../../../issues/744) |  | A full run of the gate's tests takes less time, and runs wait less for each other |  |

### Without a milestone

| Issue | | What | Where it stands |
|---|---|---|---|

## Not in an issue

| | What |
|---|---|
| 🟡 | A search reads OR as nothing; quoted text is checked in at most 20,000 passages a segment |
| 🟡 | Mail: the public sample messages are read, an appointment is found by its place and its day; tasks and a contact's telephone numbers are not read as fields |
| ❌ | Optional parts: each by its test, none begun |
