# Status

The branch v4 on 2026-12-24: 34 issues open, 221 closed; 57,725 lines in eighteen crates, 4,179 tests. Decisions:
[AGENTS.md](../AGENTS.md). Numbers: [evidence.md](evidence.md).

✅ met · 🟡 partly · ❌ not met or not begun · 🔧 feature · 🐞 defect · 📏 measurement · 🧪 proof · 🚧 gate · 👤 waits for the
owner · 🖥 needs the GPU

## Milestones

| | Milestone | Closed | Open | Done when | Today |
|---|---|---|---|---|---|
| 🟡 | 1 Tests and gate | 51 | 7 | The whole gate is green | The commit bar is green on every crate; mutation and attack are owed for what changed |
| 🟡 | 2 Runtime | 42 | 10 | A sync encodes 344,000 tokens a second | 377,695 on a TensorRT engine; the model is loaded once and freed after five idle minutes; the packages are public and the setup command fetches them by name; setup brings the libraries of the RTX route from their publisher; TensorRT becomes the one GPU route with the release of ONNX Runtime that holds the correction |
| ✅ | 3 Ranking | 5 | 0 | Fused nDCG@10 rises as screened | .7433 to .7679 at p95 91 ms; the package is public and fetched by name |
| 🟡 | 4 A build that finishes | 10 | 1 | Ten million abstracts: under 64 segments, under 4 GB | At most 50 live segments and 3.1 GiB with the model beside; one repeat on an idle GPU owed |
| 🟡 | 5 A search that scales | 12 | 3 | The search targets of [storage.md](storage.md) | Median 93 ms, p95 137 ms on 12.4 million passages; the vector step 28 ms against 15, accepted for now; scaling at four sizes owed |
| 🟡 | 6 Documents | 30 | 8 | Office files cited by page; scans at a measured rate | Word, Excel, PowerPoint, PDF text, mail, archives, notes, pictures as pages; reading by a model is cut into issues and its candidates are measured; no model chosen |
| ❌ | 7 Reference knowledge base |  |  | 135 million passages built and measured | Last of all, by the owner's word; scaling is measured at four sizes first |
| 🟡 | 8 Hardening | 41 | 3 | Every function mutated and attacked | Store heals, tokens scoped, the door speaks TLS 1.3; ten crates reviewed before their mutation run and their findings mended or in work; four areas read whole twice before their mutation run; the remote worker's link speaks TLS 1.3 too |

## Bars

| | Bar | Target | Measured | Issue |
|---|---|---|---|---|
| ✅ | Tokens a second in a sync | 344,000 | 377,695 on the engine route (15.4 GB of GPU memory), 284,454 on the RTX provider (2.1 GB), 1,119 on the CPU | [#566](../../../issues/566) |
| ✅ | The model beside a sync | 96% of the worker alone | 96.0%; the largest search meanwhile 58.9 ms |  |
| ✅ | GPU memory after the last call | free within five minutes | free; words answer in 9 to 63 ms while the model loads |  |
| ✅ | Ranking, fused nDCG@10 on 12 sets | rises as screened | .7433 to .7679, 1,279 pairs a second |  |
| 🟡 | Live segments, first sync of ten million abstracts | under 64 | 50 while the words come in with the model beside, 27 after; 45 with words alone, 101 before the merges grew with the crowd; one repeat on an idle GPU owed | [#347](../../../issues/347) |
| 🟡 | Engine memory in that sync | 4 GB besides the 512 MiB cache | 3.1 GiB at the peak with the model beside, 1.9 at the median after the words; 2.8 with words alone (5.35 before); one repeat on an idle GPU owed | [#347](../../../issues/347) |
| ✅ | Door and status on 12.4 million passages |  | 205 ms to the door, 159 ms for status |  |
| 🟡 | A search on 12.4 million passages | 16 to 32 words under 400 ms at p95; the vectors within 15 ms | median 93 ms, p95 137 ms over 300 questions; 16 to 32 words 118 and 147 ms; the vector step 28 ms, accepted for now | [#584](../../../issues/584) [#490](../../../issues/490) |
| 🟡 | Vectors by cluster, recall@200 | .953 | .952 on 3 million vectors; 12.4 million through the engine owed | [#584](../../../issues/584) |
| 🟡 | The last fold of a first sync | a small share of the sync | 7 minutes on one core before; 11 times as fast with 32 threads on one file, whole sync not timed | [#452](../../../issues/452) |
| ❌ | Pages a second of the reading model | 10 on a GPU, end to end | small pipelines through Python on the reference GPU: 3.7 to 11.5; the layout network alone 63 to 86; the readers' accuracy read for 13 models, their speed owed; no choice yet | [#221](../../../issues/221) |
| ❌ | Proof | every function mutated and attacked | ten crates and the gate tool proven once; changed functions owe it again; four areas read whole twice before their run, 23 major findings in work | [#197](../../../issues/197) [#195](../../../issues/195) [#599](../../../issues/599) |

## Open issues

### 1 Tests and gate

| Issue | | What | Where it stands |
|---|---|---|---|
| [#180](../../../issues/180) | 🚧 | gate: proof is owed at the bar, and faults carry their package | decided: the reading step of the bar comes after the pass of #195 |
| [#403](../../../issues/403) | 🚧 | A coverage run that stalled or lost measurements says so | draft of the coverage part exists, unreviewed |
| [#407](../../../issues/407) | 🚧 | Every dependency is read or exempted for a stated reason, and exemptions only fall | 67 dependencies exempted |
| [#443](../../../issues/443) | 🚧 | The package step runs whole on each platform, and the notices cover the runtime once it is shipped | decided: the PDF library's archive is fetched anew with its licence folder |
| [#465](../../../issues/465) | 🚧 | The gate's turns, advisories and bans: what their review found | 20 findings; 2 fixed |
| [#466](../../../issues/466) | 🚧 | Allowlist hashes, layout and notices: what their review found | 17 findings |
| [#505](../../../issues/505) | 🚧 | A program built alone gets other features of its crates than the tests |  |

### 2 Runtime

| Issue | | What | Where it stands |
|---|---|---|---|
| [#195](../../../issues/195) | 🧪 | Proof and attack: model, infer and encode | five crates never mutated or attacked |
| [#197](../../../issues/197) | 🚧 | The whole gate passes | owed by every function changed since its proof |
| [#277](../../../issues/277) | 📏👤🖥 | Experiment: the last step runs on the user's machine: what the project prepares for it, and how full speed is built there | waits for ONNX Runtime's release with its correction, merged there on 2026-11-17 |
| [#280](../../../issues/280) | 🔧🖥 | A remote worker runs every model: it fetches its own package and serves each route | the link speaks TLS 1.3 and nothing else, and a worker turns callers away past its cap; owed: a run on the GPU over a network address against a local worker, a run between two machines; the setup's third choice waits for the owner |
| [#404](../../../issues/404) | 🐞 | A model worker ends when its engine is gone | a stuck worker ends by itself; one run with a real GPU runtime owed |
| [#477](../../../issues/477) | 🐞 | The boundary to the GPU runtime: what the audit found | a hung run is ended, a listening worker holds a cap of callers; four findings are left, one of them a call that hangs in a real GPU runtime |
| [#498](../../../issues/498) | 📏 | The fast route on a Mac: Core ML through ONNX Runtime |  |
| [#501](../../../issues/501) | 👤 | The release avenues: archives, a wheel on PyPI, and what follows | holds the fetch of every package before a release (#522) and the JPEG decoder before ARM (#567) |
| [#562](../../../issues/562) | 🔧👤 | The setup command offers the GPU routes that fit the machine, a licence accepted by its name | the setup command is whole and ran on the GPU, 85 seconds from an empty home to ready; each step says its milliseconds; owed: the third choice, a worker on another machine, and which file name of the CUDA runtime Linux asks for |
| [#566](../../../issues/566) | 📏🖥 | The TensorRT route fits the GPU: its engine holds 15.4 GB for the embedding model today | the 15.4 GB come from the largest shape, not the model; holds the first load (#278); four shapes to measure |

### 3 Ranking and 4 A build that finishes

| Issue | | What | Where it stands |
|---|---|---|---|
| [#347](../../../issues/347) |  | Measured: peak build memory passes 4 GB besides the cache | 3.1 GiB at the peak with the model beside (bar 4), 2.8 with words alone; at most 50 live segments (45 with words alone, 101 before the merges of #590); one repeat on an idle GPU owed |

### 5 A search that scales

| Issue | | What | Where it stands |
|---|---|---|---|
| [#452](../../../issues/452) | 📏 | A first sync ends without a tail of folding its vector files | joins run while the model encodes and cells are clustered on idle threads; whole sync not timed |
| [#490](../../../issues/490) |  | Encoding a question takes a flat 34 ms whatever its length |  |
| [#584](../../../issues/584) | 📏🖥 | Scaling measured at four sizes and extrapolated to the reference knowledge base | holds what #205 and #489 left to measure; subsets of one million and a hundred thousand are cut |

### 6 Documents

| Issue | | What | Where it stands |
|---|---|---|---|
| [#221](../../../issues/221) | 📏🖥 | Experiment: the screen for the reading model | eleven readers and five small pipelines read on five sets; seven newer readers running; speed on the GPU owed |
| [#222](../../../issues/222) | 🔧🖥 | The reading model in the model worker | cut into issues (#573, #585 to #588); holds the worker's loop and the model; waits for #221 |
| [#224](../../../issues/224) | 📏🖥 | Scans end to end | holds the measurements of the cut |
| [#282](../../../issues/282) | 🔧🖥 | Pictures, charts and tables on pages that hold text are read by the model | figures on pages with text, the page that is mostly a picture and pictures inside office files are built against a fake reader; the smallest figure worth reading, a chart's own prompt and the run on the GPU wait for the model |
| [#283](../../../issues/283) | 🔧👤🖥 | The reading model is set by name, published as a package, and runs on a remote worker | first part built with a fake reader: the engine reads the waiting pages behind a sync; the command, the package and the remote reader are left |
| [#586](../../../issues/586) | 🔧 | The store keeps page records, and a sync notes the pages that wait | the index's part and the blocks of #491 are in |
| [#587](../../../issues/587) | 🔧 | Waiting pages are drawn and read in the background | the errand is built and tested against fakes; the engine runs it behind a sync (#283) |
| [#588](../../../issues/588) | 🔧 | What a model read takes its place in the document and is found | built and tested against a fake reader: the engine places what was read by a sync of its own; no model yet (#222) |

### 8 Hardening

| Issue | | What | Where it stands |
|---|---|---|---|
| [#488](../../../issues/488) | 🐞 | The door of another home's engine is taken for this home's own, and a silent one is never replaced | three reproduced findings of an independent review added: a crowded door is taken for a stale one |
| [#538](../../../issues/538) | 🚧 | Tests that run for most of their time limit | holds #481; a test above half of its limit fails the bar; the tests of the command line, engine, doors, encode and infer are shortened; those of the index, the search, the sync and the store are owed, then the fall to a third |
| [#599](../../../issues/599) | 🧪 | Whole crates read before their mutation run: what must be mended first | search, infer, index and the flow through a sync read twice: 23 major; the archives' holes are mended, two crates are with mending agents, the rest with the lanes |

### Without a milestone

| Issue | | What | Where it stands |
|---|---|---|---|
| [#388](../../../issues/388) |  | A release-time check that throughput still meets its stated bars | decided: not built for now |

## Not in an issue

| | What |
|---|---|
| 🟡 | A search reads OR as nothing; quoted text is checked in at most 20,000 passages a segment |
| 🟡 | Mail: the public sample messages are read, an appointment is found by its place and its day; tasks and a contact's telephone numbers are not read as fields |
| ❌ | Optional parts: each by its test, none begun |
