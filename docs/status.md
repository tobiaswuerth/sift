# Status

The branch v4 on 2026-12-23: 56 issues open, 186 closed; 53,026 lines in eighteen crates, 3,823 tests. Decisions:
[AGENTS.md](../AGENTS.md). Numbers: [evidence.md](evidence.md).

✅ met · 🟡 partly · ❌ not met or not begun · 🔧 feature · 🐞 defect · 📏 measurement · 🧪 proof · 🚧 gate · 👤 waits for the
owner · 🖥 needs the GPU

## Milestones

| | Milestone | Closed | Open | Done when | Today |
|---|---|---|---|---|---|
| 🟡 | 1 Tests and gate | 48 | 8 | The whole gate is green | The commit bar is green on every crate; mutation and attack are owed for what changed |
| 🟡 | 2 Runtime | 32 | 20 | A sync encodes 344,000 tokens a second | 377,695 on a TensorRT engine; the model is loaded once and freed after five idle minutes; the packages are public and the setup command fetches them by name; the libraries of the GPU routes are designed and tried, not built |
| ✅ | 3 Ranking | 5 | 0 | Fused nDCG@10 rises as screened | .7433 to .7679 at p95 91 ms; the package is public and fetched by name |
| 🟡 | 4 A build that finishes | 10 | 1 | Ten million abstracts: under 64 segments, under 4 GB | 51 segments; 5.35 GiB |
| 🟡 | 5 A search that scales | 9 | 5 | The search targets of [storage.md](storage.md) | Median 93 ms, p95 137 ms on 12.4 million passages; the vector step 28 ms against 15 |
| 🟡 | 6 Documents | 20 | 11 | Office files cited by page; scans at a measured rate | Word, Excel, PowerPoint, PDF text, mail, archives, notes; a picture is a page without text; no reading model |
| ❌ | 7 Reference knowledge base |  |  | 135 million passages built and measured | Not run: waits for the owner's go |
| 🟡 | 8 Hardening | 31 | 10 | Every function mutated and attacked | Store heals, tokens scoped, the door speaks TLS 1.3; ten crates reviewed before their mutation run and their findings mended or in work; the remote worker's link is plain TCP |

## Bars

| | Bar | Target | Measured | Issue |
|---|---|---|---|---|
| ✅ | Tokens a second in a sync | 344,000 | 377,695 on the engine route (15.4 GB of GPU memory), 284,454 on the RTX provider (2.1 GB), 1,119 on the CPU | [#566](../../../issues/566) |
| ✅ | The model beside a sync | 96% of the worker alone | 96.0%; the largest search meanwhile 58.9 ms |  |
| ✅ | GPU memory after the last call | free within five minutes | free; words answer in 9 to 63 ms while the model loads |  |
| ✅ | Ranking, fused nDCG@10 on 12 sets | rises as screened | .7433 to .7679, 1,279 pairs a second |  |
| ✅ | Live segments, first sync of ten million abstracts | under 64 | 51 while words are indexed, 13 while the model encodes |  |
| ❌ | Engine memory in that sync | 4 GB besides the 512 MiB cache | 5.35 GiB at the peak, 4.53 at the median; two of four changes in (a record's address in 21 bytes, records read 1 MiB at a time), about 1.3 GiB saving computed, measurement owed | [#347](../../../issues/347) |
| ✅ | Door and status on 12.4 million passages |  | 205 ms to the door, 159 ms for status |  |
| 🟡 | A search on 12.4 million passages | 16 to 32 words under 400 ms at p95; the vectors within 15 ms | median 93 ms, p95 137 ms over 300 questions; 16 to 32 words 118 and 147 ms (1,165 and 1,691 before); the vector step 28 ms, accepted for now | [#489](../../../issues/489) [#490](../../../issues/490) |
| 🟡 | Vectors by cluster, recall@200 | .953 | .952 on 3 million vectors; 12.6 million through the engine owed | [#205](../../../issues/205) |
| 🟡 | The last fold of a first sync | a small share of the sync | 7 minutes on one core before; 11 times as fast with 32 threads on one file, whole sync not timed | [#452](../../../issues/452) |
| ❌ | Pages a second of the reading model | about 10 | speed not measured; accuracy read for 11 of 18 models on five sets; no model chosen | [#221](../../../issues/221) |
| ❌ | Proof | every function mutated and attacked | ten crates and the gate tool proven once; changed functions owe it again | [#197](../../../issues/197) [#195](../../../issues/195) |

## Open issues

### 1 Tests and gate

| Issue | | What | Where it stands |
|---|---|---|---|
| [#180](../../../issues/180) | 🚧 | gate: proof is owed at the bar, and faults carry their package | an older draft exists, being assessed |
| [#403](../../../issues/403) | 🚧 | A coverage run that stalled or lost measurements says so | draft of the coverage part exists, unreviewed |
| [#407](../../../issues/407) | 🚧 | Every dependency is read or exempted for a stated reason, and exemptions only fall | 67 dependencies exempted |
| [#443](../../../issues/443) | 🚧 | The package step runs whole on each platform, and the notices cover the runtime once it is shipped | decided: the PDF library's archive is fetched anew with its licence folder |
| [#465](../../../issues/465) | 🚧 | The gate's turns, advisories and bans: what their review found | 20 findings; 2 fixed |
| [#466](../../../issues/466) | 🚧 | Allowlist hashes, layout and notices: what their review found | 17 findings |
| [#481](../../../issues/481) | 🚧 | Tests that take seconds run out of their ten when the machine is busy | convert's and the engine's tests done; the rest is #538 |
| [#505](../../../issues/505) | 🚧 | A program built alone gets other features of its crates than the tests |  |

### 2 Runtime

| Issue | | What | Where it stands |
|---|---|---|---|
| [#195](../../../issues/195) | 🧪 | Proof and attack: model, infer and encode | five crates never mutated or attacked |
| [#197](../../../issues/197) | 🚧 | The whole gate passes | owed by every function changed since its proof |
| [#273](../../../issues/273) | 📏👤 | Decided: sift provides its models as packages on Hugging Face; each model's licence is read before it is published | both packages public and fetched by name |
| [#277](../../../issues/277) | 📏👤🖥 | Experiment: the last step runs on the user's machine: what the project prepares for it, and how full speed is built there |  |
| [#278](../../../issues/278) | 🔧🖥 | The first load on a GPU says what it does, and what was prepared for it comes with the package |  |
| [#279](../../../issues/279) | 📏👤🖥 | Experiment and decision: the GPU libraries reach a user's machine without a build | designed; tried on the GPU: ten files for the TensorRT route, the folder on the worker's search path, no connection seen |
| [#280](../../../issues/280) | 🔧🖥 | A remote worker runs every model: it fetches its own package and serves each route | link is plain TCP |
| [#404](../../../issues/404) | 🐞 | A model worker ends when its engine is gone | a stuck worker ends by itself; check with a real GPU runtime owed |
| [#464](../../../issues/464) | 🐞 | The package fetch: what its review found | 8 of 18 findings fixed |
| [#475](../../../issues/475) | 🐞 | The model graph's numbers: what the audit found | a passage without a vector is left out of meaning and reported, bad weights refuse a model; the rest is open |
| [#477](../../../issues/477) | 🐞 | The boundary to the GPU runtime: what the audit found | a hung run is ended; the rest is open |
| [#498](../../../issues/498) | 📏 | The fast route on a Mac: Core ML through ONNX Runtime |  |
| [#500](../../../issues/500) | 🔧 | sift setup: the one place that downloads, a wizard for a person and flags for an agent | the wizard, the flags and the fetch by name are in; the GPU routes are #561 and #562 |
| [#501](../../../issues/501) | 👤 | The release avenues: archives, a wheel on PyPI, and what follows |  |
| [#508](../../../issues/508) | 🔧 | The store itself says which passages have no vector |  |
| [#510](../../../issues/510) | 🐞 | A batch of nothing but passages without a vector costs a start of the model |  |
| [#522](../../../issues/522) | 🚧 | A reviewer's command that fetches every provided package before a release |  |
| [#561](../../../issues/561) | 🔧 | The libraries of a GPU route are fetched file by file from their publishers | designed |
| [#562](../../../issues/562) | 🔧👤 | The setup command offers the GPU routes that fit the machine, a licence accepted by its name | decided: TensorRT is the default, with one line that names its licence |
| [#566](../../../issues/566) | 📏🖥 | The TensorRT route fits the GPU: its engine holds 15.4 GB for the embedding model today |  |

### 3 Ranking and 4 A build that finishes

| Issue | | What | Where it stands |
|---|---|---|---|
| [#347](../../../issues/347) |  | Measured: peak build memory passes 4 GB besides the cache | 5.35 GiB peak, the bar is 4.5; two of four changes in, measurement owed |

### 5 A search that scales

| Issue | | What | Where it stands |
|---|---|---|---|
| [#205](../../../issues/205) | 📏🖥 | Experiment: clusters per segment on ten million real vectors | fused nDCG on 12.6M vectors through the engine owed |
| [#452](../../../issues/452) | 📏 | A first sync ends without a tail of folding its vector files | joins run while the model encodes and cells are clustered on idle threads; whole sync not timed |
| [#489](../../../issues/489) |  | The vector step at 28 ms against a bar of 15: what a faster one would cost | parked |
| [#490](../../../issues/490) |  | Encoding a question takes a flat 34 ms whatever its length |  |
| [#491](../../../issues/491) | 🔧 | The word, text and catalog sections in blocks of 4 KiB |  |

### 6 Documents

| Issue | | What | Where it stands |
|---|---|---|---|
| [#221](../../../issues/221) | 📏🖥 | Experiment: the screen for the reading model | accuracy read for 11 of 18 on five sets; charts need a prompt of their own; no speed, no choice |
| [#222](../../../issues/222) | 🔧🖥 | The reading model in the model worker | all three model families run through ONNX Runtime on the CPU |
| [#224](../../../issues/224) | 📏🖥 | Scans end to end |  |
| [#282](../../../issues/282) | 🔧🖥 | Pictures, charts and tables on pages that hold text are read by the model |  |
| [#283](../../../issues/283) | 🔧👤🖥 | The reading model is set by name, published as a package, and runs on a remote worker |  |
| [#442](../../../issues/442) | 🔧👤 | Mail: double-byte code pages, the fields of an appointment, mail-parser's checked reading | code pages and fields in; left: the owner's point on checked reading |
| [#486](../../../issues/486) |  | PDF: status names the cause of a page that cannot be read |  |
| [#487](../../../issues/487) |  | Word and OpenDocument: what a picture says about itself is read alike and stands apart |  |
| [#551](../../../issues/551) | 🔧 | Reading a document without text says why it has none | built |
| [#557](../../../issues/557) | 🐞 | A file that failed at a limit is read again once the limit is raised |  |
| [#567](../../../issues/567) | 🚧 | The JPEG decoder moves past the fault in its ARM kernel before the first ARM build | waits for the first ARM build |

### 8 Hardening

| Issue | | What | Where it stands |
|---|---|---|---|
| [#488](../../../issues/488) | 🐞 | The door of another home's engine is taken for this home's own, and a silent one is never replaced |  |
| [#525](../../../issues/525) | 🐞 | A sync that fails leaves no files behind |  |
| [#528](../../../issues/528) | 🔧 | The clock moves out of the module of file access |  |
| [#538](../../../issues/538) | 🚧 | Tests that run for most of their time limit | convert's and the engine's done |
| [#543](../../../issues/543) | 🐞 | serve: what the review before its mutation run found | mended, not landed |
| [#545](../../../issues/545) | 🐞 | proto: what the review before its mutation run found | both major findings and the reader's bounds in; three points of design left |
| [#546](../../../issues/546) | 🐞 | start: what the review before its mutation run found | mended, not landed |
| [#547](../../../issues/547) | 🐞 | reach: what the review before its mutation run found | mended, not landed |
| [#556](../../../issues/556) | 🐞 | What an independent review of filters, batches and refusals found | the lost record in; sparse columns and the pool built |
| [#564](../../../issues/564) | 🐞 | An answer that lists a collection's field names has no bound |  |

### Without a milestone

| Issue | | What | Where it stands |
|---|---|---|---|
| [#388](../../../issues/388) |  | A release-time check that throughput still meets its stated bars | decided: not built for now |

## Not in an issue

| | What |
|---|---|
| 🟡 | A search reads OR as nothing; quoted text is checked in at most 20,000 passages a segment |
| ❌ | Optional parts: each by its test, none begun |
