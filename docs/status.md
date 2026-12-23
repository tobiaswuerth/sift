# Status

The branch v4 on 2026-12-23: 38 issues open, 127 closed; 41,255 lines in seventeen crates, 3,099 tests. Decisions:
[AGENTS.md](../AGENTS.md). Numbers: [evidence.md](evidence.md).

✅ met · 🟡 partly · ❌ not met or not begun · 🔧 feature · 🐞 defect · 📏 measurement · 🧪 proof · 🚧 gate · 👤 waits for the
owner · 🖥 needs the GPU

## Milestones

| | Milestone | Closed | Open | Done when | Today |
|---|---|---|---|---|---|
| 🟡 | 1 Tests and gate | 47 | 6 | The whole gate is green | The commit bar is green on every crate; mutation and attack are owed for what changed |
| 🟡 | 2 Runtime | 25 | 11 | A sync encodes 344,000 tokens a second | 377,695 on a TensorRT engine; the model is loaded once and freed after five idle minutes; no package published |
| ✅ | 3 Ranking | 4 | 1 | Fused nDCG@10 rises as screened | .7433 to .7679 at p95 91 ms; the package is not published |
| 🟡 | 4 A build that finishes | 10 | 1 | Ten million abstracts: under 64 segments, under 4 GB | 51 segments; 5.35 GiB |
| 🟡 | 5 A search that scales | 7 | 4 | The search targets of [storage.md](storage.md) | Median 244 ms on 12.4 million passages; long questions over a second |
| 🟡 | 6 Documents | 15 | 10 | Office files cited by page; scans at a measured rate | Word, Excel, PowerPoint, PDF text, mail, archives, notes; no pictures and no reading model |
| ❌ | 7 Reference knowledge base |  |  | 135 million passages built and measured | Not run: waits for the owner's go |
| 🟡 | 8 Hardening | 19 | 4 | Every function mutated and attacked | Store heals, tokens scoped, the door speaks TLS 1.3; the remote worker's link is plain TCP |

## Bars

| | Bar | Target | Measured | Issue |
|---|---|---|---|---|
| ✅ | Tokens a second in a sync | 344,000 | 377,695 on the engine route, 284,454 on the RTX provider, 1,119 on the CPU |  |
| ✅ | The model beside a sync | 96% of the worker alone | 96.0%; the largest search meanwhile 58.9 ms |  |
| ✅ | GPU memory after the last call | free within five minutes | free; words answer in 9 to 63 ms while the model loads |  |
| ✅ | Ranking, fused nDCG@10 on 12 sets | rises as screened | .7433 to .7679, 1,279 pairs a second |  |
| ✅ | Live segments, first sync of ten million abstracts | under 64 | 51 while words are indexed, 13 while the model encodes |  |
| ❌ | Engine memory in that sync | 4 GB besides the 512 MiB cache | 5.35 GiB at the peak, 4.53 at the median | [#347](../../../issues/347) |
| ✅ | Door and status on 12.4 million passages |  | 205 ms to the door, 159 ms for status |  |
| 🟡 | A search on 12.4 million passages | 16 to 32 words under 400 ms at p95; the vectors within 15 ms | median 211 ms, p95 288 ms; 16 to 32 words 248 and 325 ms (1,165 and 1,691 before the lists were read in stretches); the vector step 127 ms | [#473](../../../issues/473) |
| 🟡 | Vectors by cluster, recall@200 | .953 | .952 on 3 million vectors; 12.6 million through the engine owed | [#205](../../../issues/205) |
| 🟡 | The last fold of a first sync | a small share of the sync | 7 minutes on one core before; 11 times as fast with 32 threads on one file, whole sync not timed | [#452](../../../issues/452) |
| ❌ | Pages a second of the reading model | about 10 | not measured: 4 of 18 models read for accuracy | [#221](../../../issues/221) |
| ❌ | Proof | every function mutated and attacked | ten crates and the gate tool proven once; changed functions owe it again | [#197](../../../issues/197) [#195](../../../issues/195) |

## Open issues

### 1 Tests and gate

| Issue | | What | Where it stands |
|---|---|---|---|
| [#180](../../../issues/180) | 🚧 | gate: proof is owed at the bar, and faults carry their package | an older draft exists, being assessed |
| [#403](../../../issues/403) | 🚧 | A coverage run that stalled or lost measurements says so | draft of the coverage part exists, unreviewed |
| [#407](../../../issues/407) | 🚧 | Every dependency is read or exempted for a stated reason, and exemptions only fall | 67 dependencies exempted |
| [#443](../../../issues/443) | 👤 | The package step runs whole on each platform, and the notices cover the runtime once it is shipped | needs the PDF library's licence folder |
| [#465](../../../issues/465) | 🚧 | The gate's turns, advisories and bans: what their review found | 20 findings; 2 fixed |
| [#466](../../../issues/466) | 🚧 | Allowlist hashes, layout and notices: what their review found | 17 findings |

### 2 Runtime

| Issue | | What | Where it stands |
|---|---|---|---|
| [#195](../../../issues/195) | 🧪 | Proof and attack: model, infer and encode | five crates never mutated or attacked |
| [#197](../../../issues/197) | 🚧 | The whole gate passes | owed by every function changed since its proof |
| [#273](../../../issues/273) | 📏👤 | Decided: sift provides its models as packages on Hugging Face; each model's licence is read before it is published | organisation name |
| [#276](../../../issues/276) | 📏👤🖥 | The embedding package is published and fetched by its name | after the reading model's benchmark |
| [#277](../../../issues/277) | 📏👤🖥 | Experiment: the last step runs on the user's machine: what the project prepares for it, and how full speed is built there |  |
| [#278](../../../issues/278) | 🔧🖥 | The first load on a GPU says what it does, and what was prepared for it comes with the package |  |
| [#279](../../../issues/279) | 📏👤🖥 | Experiment and decision: the GPU libraries reach a user's machine without a build |  |
| [#280](../../../issues/280) | 🔧🖥 | A remote worker runs every model: it fetches its own package and serves each route | link is plain TCP |
| [#404](../../../issues/404) | 🐞 | A model worker ends when its engine is gone | 100 runs left no worker behind; second loop owed |
| [#464](../../../issues/464) | 🐞 | The package fetch: what its review found | 8 of 18 findings fixed |
| [#470](../../../issues/470) |  | A sync through the real programs survives a model worker ended in its middle | not run with a real model |

### 3 Ranking

| Issue | | What | Where it stands |
|---|---|---|---|
| [#281](../../../issues/281) | 📏👤🖥 | The ranking package is published and fetched by its name | after the reading model's benchmark |

### 4 A build that finishes

| Issue | | What | Where it stands |
|---|---|---|---|
| [#347](../../../issues/347) |  | Measured: peak build memory passes 4 GB besides the cache | 5.35 GiB peak, the bar is 4.5 |

### 5 A search that scales

| Issue | | What | Where it stands |
|---|---|---|---|
| [#205](../../../issues/205) | 📏🖥 | Experiment: clusters per segment on ten million real vectors | fused nDCG on 12.6M vectors through the engine owed |
| [#212](../../../issues/212) | 📏 | Measured: bytes read per search, by section |  |
| [#452](../../../issues/452) | 📏 | A first sync ends without a tail of folding its vector files | cells clustered on idle threads; whole sync not timed |
| [#473](../../../issues/473) | 🐞 | A question of 16 to 32 words takes over a second on 12 million passages | median 1,160 ms for 16 to 32 words |

### 6 Documents

| Issue | | What | Where it stands |
|---|---|---|---|
| [#221](../../../issues/221) | 📏🖥 | Experiment: the screen for the reading model | 4 of 18 models read; no speed yet |
| [#222](../../../issues/222) | 🔧🖥 | The reading model in the model worker | all three model families run through ONNX Runtime on the CPU |
| [#224](../../../issues/224) | 📏🖥 | Scans end to end |  |
| [#282](../../../issues/282) | 🔧🖥 | Pictures, charts and tables on pages that hold text are read by the model |  |
| [#283](../../../issues/283) | 🔧👤🖥 | The reading model is set by name, published as a package, and runs on a remote worker |  |
| [#439](../../../issues/439) | 🔧👤 | Pictures are decoded and handed to the reading model |  |
| [#440](../../../issues/440) | 🔧 | OpenDocument, rich text and notebooks: what the first readers leave out |  |
| [#441](../../../issues/441) | 🔧 | PDF: paragraphs, the cause of a page that cannot be read, one binding for the process, a long test |  |
| [#442](../../../issues/442) | 🔧👤 | Mail: double-byte code pages, the fields of an appointment, mail-parser's checked reading | needs a decoder crate |
| [#467](../../../issues/467) | 🐞 | The document readers: what is left after the review fixes | 1 not fixed, 9 in part, 12 new |

### 8 Hardening

| Issue | | What | Where it stands |
|---|---|---|---|
| [#450](../../../issues/450) | 🔧 | status tells when the door's certificate ends, a week ahead |  |
| [#454](../../../issues/454) | 🔧 | One crate holds the outgoing connection: reach, TLS join and HTTP exchange | the connection is written three times |
| [#462](../../../issues/462) | 🐞 | A rename that Windows denies for a moment fails the write | seen once |
| [#463](../../../issues/463) | 🐞 | A door file answered by a program that is no sift door is taken for no door | seen once |

### Without a milestone

| Issue | | What | Where it stands |
|---|---|---|---|
| [#388](../../../issues/388) |  | A release-time check that throughput still meets its stated bars | decided: not built for now |

## Not in an issue

| | What |
|---|---|
| 🟡 | A search reads OR as nothing; quoted text is checked in at most 20,000 passages a segment |
| ❌ | Optional parts: each by its test, none begun |
