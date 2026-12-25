# Status

The branch v4 on 2026-12-25: 28 issues open, 227 closed; 80,283 lines in eighteen crates, 5,729 tests. Decisions:
[AGENTS.md](../AGENTS.md). Numbers: [evidence.md](evidence.md).

✅ met · 🟡 partly · ❌ not met or not begun · 🔧 feature · 🐞 defect · 📏 measurement · 🧪 proof · 🚧 gate · 👤 waits for the
owner · 🖥 needs the GPU

## Milestones

| | Milestone | Closed | Open | Done when | Today |
|---|---|---|---|---|---|
| 🟡 | 1 Tests and gate | 52 | 6 | The whole gate is green | The commit bar is green on every crate; mutation and attack are owed for what changed |
| 🟡 | 2 Runtime | 42 | 10 | A sync encodes 344,000 tokens a second | 377,695 on a TensorRT engine; the model is loaded once and freed after five idle minutes; the packages are public and the setup command fetches them by name; setup brings the libraries of the RTX route from their publisher; TensorRT becomes the one GPU route with the release of ONNX Runtime that holds the correction |
| ✅ | 3 Ranking | 5 | 0 | Fused nDCG@10 rises as screened | .7433 to .7679 at p95 91 ms; the package is public and fetched by name |
| 🟡 | 4 A build that finishes | 10 | 1 | Ten million abstracts: under 64 segments, under 4 GB | At most 48 live segments and 3.4 GiB with the model beside, on an idle GPU |
| 🟡 | 5 A search that scales | 12 | 3 | The search targets of [storage.md](storage.md) | Median 93 ms, p95 137 ms on 12.4 million passages; the vector step 28 ms against 15, accepted for now; scaling at four sizes owed |
| 🟡 | 6 Documents | 33 | 5 | Office files cited by page; scans at a measured rate | Word, Excel, PowerPoint, PDF text, mail, archives, notes, pictures as pages; reading by a model is cut into issues and its candidates are measured; no model chosen |
| ❌ | 7 Reference knowledge base |  |  | 135 million passages built and measured | Last of all, by the owner's word; scaling is measured at four sizes first |
| 🟡 | 8 Hardening | 42 | 2 | Every function mutated and attacked | Store heals, tokens scoped, the door speaks TLS 1.3; ten crates reviewed before their mutation run and their findings mended or in work; four areas read whole twice before their mutation run; the remote worker's link speaks TLS 1.3 too |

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
| ❌ | Pages a second of the reading model | 10 on a GPU, end to end | small pipelines through Python on the reference GPU: 3.7 to 11.5; the layout network alone 63 to 86; the readers' accuracy read for 13 models, their speed owed; no choice yet | [#221](../../../issues/221) |
| ❌ | Proof | every function mutated and attacked | ten crates and the gate tool proven once; changed functions owe it again; search is read and mended for its run, six more crates are being read, the rest waits | [#197](../../../issues/197) [#195](../../../issues/195) [#599](../../../issues/599) |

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

### 2 Runtime

| Issue | | What | Where it stands |
|---|---|---|---|
| [#195](../../../issues/195) | 🧪 | Proof and attack: model, infer and encode | five crates never mutated or attacked |
| [#197](../../../issues/197) | 🚧 | The whole gate passes | owed by every function changed since its proof |
| [#277](../../../issues/277) | 📏👤🖥 | Experiment: the last step runs on the user's machine: what the project prepares for it, and how full speed is built there | waits for ONNX Runtime's release with its correction, merged there on 2026-11-17 |
| [#280](../../../issues/280) | 🔧🖥 | A remote worker runs every model: it fetches its own package and serves each route | TLS on the link, with no plain option, for all three models; a run over the network address on the GPU and one between two machines are owed; a worker on another machine as the setup's third choice waits for the owner |
| [#404](../../../issues/404) | 🐞 | A model worker ends when its engine is gone | a stuck worker ends by itself; one run with a real GPU runtime owed |
| [#477](../../../issues/477) | 🐞 | The boundary to the GPU runtime: what the audit found | a hung run is ended and the callers are capped; a review of every number on the way through the GPU found no fault of the graph and left a list: traces for a GPU that fails, bounds on a call, the check of the 16-bit graph; the hang in a real GPU runtime is owed |
| [#498](../../../issues/498) | 📏 | The fast route on a Mac: Core ML through ONNX Runtime |  |
| [#501](../../../issues/501) | 👤 | The release avenues: archives, a wheel on PyPI, and what follows | holds the fetch of every package before a release (#522) and the JPEG decoder before ARM (#567) |
| [#562](../../../issues/562) | 🔧👤 | The setup command offers the GPU routes that fit the machine, a licence accepted by its name | the setup command stands and says how long each step took; its third choice and one file name of the CUDA runtime on Linux wait |
| [#566](../../../issues/566) | 📏🖥 | The TensorRT route fits the GPU: its engine holds 8.2 GB for the embedding model, 15.6 before | the RTX route in a sync is mended (270 to 1,070 passages a second, the worker's memory 6 to 0.6 GiB); the engine's shape is measured over 372 builds and its rows hold 4,096 tokens (8.2 GB held in a sync, 15.6 before, at the same speed); the worker runs a call in batches of its engine's tuned size (a sync 8.5% faster); an engine is built at a rung and says its size beside itself: in a sync 32 rows are as fast as 64 with 3.6 GB less, 16 rows 11% slower, and a ranking engine of 20 rows ranks as fast as one of 100 with 0.5 GB less, so the ladder ends at 32 rows and an engine built without a size is that one (20 pairs for ranking); left: the rung by free memory, a command to calibrate, the check at a reload, one account of GPU memory |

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
| [#221](../../../issues/221) | 📏🖥 | Experiment: the screen for the reading model | 39 runs of readers and small pipelines scored for accuracy on five sets; the three chosen are timed on the GPU: the fast pipeline with the layout network needs 9.6 ms a page; the reader's decoder in a form of sift's own writes 9,800 tokens a second with 64 regions in flight and no longer slows with length, so an average table costs about 43 ms where it cost 126; the owner's word: every picture is described; as the packer writes it the decoder gives the published model's tokens in half precision (96 of 96); after six seconds the driver halves the GPU's clock under this load, and a power mode for the program alone does not hold it; owed: the second reader in that form, the processor's share of a page, the quality of the joined design |
| [#222](../../../issues/222) | 🔧🖥 | The reading model in the model worker | cut into issues (#573, #585 to #588); the worker's loop around a reading model is in, tested with a scripted one; the decoder's form is measured (#221); the packer writes the reader from the published weights (the picture side, the decoder, its join and its empty caches), held in the gate against a second reader in plain code; a region's picture is sized, resampled, cut, prompted and read to text by sift's own code on the CPU, and three real regions come out to the letter as the original model writes them; the pack command makes the published reader a package named by its contents, with a reference that a load checks; the engine command builds a reader's five engines, and by hand the reader writes its reference and three real regions on the GPU as the original does; the pictures of a batch are prepared on all of the worker's threads; the layout network that finds a page's regions is written by the packer from the published weights and agrees with the original on three pages, in half precision by the boxes it keeps, and is a package of its own with a reference that a load checks; the steps before and after the layout network agree with the original on three pages, and the worker program, given both packages, serves pages through layout and reader, on the processor or on both models' engines (run by hand on a GPU: three public pages come back whole, in 11 s); the reader's 64 seats are filled again as regions end, across pages (a stream of 24 pages at 0.9 pages a second with every word through the reader, 0.28 before); the text of a page is read line by line by two small networks (#678), on the processor or on engines of their own, and only tables, charts and formulas go to the reader (48 scanned pages through the engine at about three pages a second, by hand and rough); a load proves that a refill keeps its rows, a region cut at its bound ends its page there, and a region too thin to read is left out; owed: the model that describes pictures, the speed against the bar of ten pages a second, the GPU's clock that halves under the reader's loop, pages from a listening worker |
| [#224](../../../issues/224) | 📏🖥 | Scans end to end | holds the measurements of the cut |
| [#282](../../../issues/282) | 🔧🖥 | Pictures, charts and tables on pages that hold text are read by the model | figures on pages with text and pictures inside office files are found, drawn and read, the latter held by a test through the engine; a header or footer that repeats the page before is dropped once the worker marks them; what needs the model waits for #221 and #222: the smallest figure, tables beside their text, the run on the GPU |
| [#283](../../../issues/283) | 🔧👤🖥 | The reading model is set by name, published as a package, and runs on a remote worker | the engine reads waiting pages behind a sync; `sift reader FOLDER` sets the model by the folder of its packages, on TensorRT or the processor of this machine; with `--worker` on another machine, over TLS, for one engine at a time; owed: the package by name, whose upload waits for the owner |

### 8 Hardening

| Issue | | What | Where it stands |
|---|---|---|---|
| [#538](../../../issues/538) | 🚧 | Tests that run for most of their time limit | the slow tests of eight crates are shortened; by the owner's word of 2026-12-24 a slow test is said and fails nothing, and its list is read at a release; a limit against hangs that follows the machine's speed is owed |
| [#599](../../../issues/599) | 🧪 | Whole crates read before their mutation run: what must be mended first | search read six times and by a panel of five, mended and landed; the panel's findings in infer are being mended; index and sync are with the search lane, six crates with the hardening lane, core in its first read |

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
