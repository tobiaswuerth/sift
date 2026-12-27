# Engine

Processes, scheduling, the model runtime, hardware, and what crosses machines. Marks as in
[README.md](README.md).

## 1. Shape

sift is written in Rust [M 11] and runs in three roles, each a process of its own: the engine with its doors, the
model worker, and the convert worker ([documents.md](documents.md)). The engine starts its workers; a model worker
can also be started by hand on another machine.

- **Separate processes** are required: they keep a crashing driver, a hostile file and the GPU's memory away from
  the engine, and let a worker end to give the GPU back.
- **Two programs, shipped together** (decided by the owner on 2026-12-18): `sift` is the engine with its command
  line and doors, `sift-model` the model worker. The GPU build needs its own toolchain, and `sift` stays small and
  starts fast for every call.
- No convert worker exists yet.

Crates are layers, each depending only on earlier ones, enforced by the gate: `core` (no I/O), `store`, `index`,
`sched`, `proto`, `model`, `infer`, `encode`, `sync`, `search`, `engine`, `serve`, `cli`.

## 2. One pool

| Rule | Standing, state | Evidence |
|---|---|---|
| All CPU work runs on one pool with as many threads as cores | Required, built | A sync without a model: 33,000-58,000 passages/s [M 7] |
| A sync is a chain of stages with bounded queues between them; a free thread takes the stage furthest downstream that has input and room. So the slowest stage draws the threads, and nobody sets a parallelism | Built | One loop for all stages left the GPU 80% busy in sift 3 [M 10] |
| Work that splits into pieces (the clustering of a segment's cells) is shared with the pool's idle threads: ranked below every stage, not taken while a search runs, at most 1,024 pieces waiting; the caller works on them too, so it never waits for a thread | Built | The last fold of a first sync of 12.4 million passages clustered its 3.6 million vectors one cell at a time on one core, for seven minutes [#452] |
| Batches are cut by tokens from a window sorted by length, not by count | Cited, built | Batching from measured timings raised throughput by 26-47% [W7147250517] |
| A search runs ahead of bulk work: on the pool by deadline, on the worker ahead of any queued batch | Required, built | Searches took 1.8-3.3 s when bulk yielded only inside a model call [M 10]; during a full feed the largest waited 58.9 ms and p95 46.4 ms, down from 158.9 and 69.3 ms [M 7] |
| A bulk batch on the GPU is capped at 25 ms from a timing table | Required, built | Feeding the GPU only while no request waits holds latency within a few percent of running alone [2611.25091]; the sync reached 96.0% of the worker alone with leases cut by the table [M 7]. A worker times each shape of the table on its second run, since a route may prepare itself for a shape at the first; on such a route it pads a batch to a ladder of sizes, so that a sync meets few shapes [M 6] |
| The feed keeps the GPU 95% busy | Required, built | Steady 97.1% (96.1-97.8) during a full feed of 100,000 passages, up from 94.7% [M 7] |

## 3. Sync

```
list > diff > read and hash > convert > cut > index words > publish > tokenize > batch > encode > attach > publish
```

- A file whose size and change time are unchanged is not read again; of a file read, only the content hash decides
  whether anything changed. The hash covers the bytes and what they are read as: files of equal bytes share one text
  only when they are read alike, so notes.txt renamed to notes.md is read anew, with its front matter.
- A file that cannot be read now, since access is denied, it changes while it is read or no convert worker could be
  started or take it, keeps what an earlier sync read of it and is read again by the next sync; a file inside an
  archive goes only once the archive was read without it. An archive that fails says nothing of another archive of
  equal bytes.
- A file over 64 MiB is hashed and then read by the convert worker from where it lies: what was converted counts for
  the hashed bytes only if the file has the size and time it was listed with after the reading too.
- An archive whose reading ends before its own text is told, as the list of a tar or of a gzip file comes last, holds
  the files read until then and no text of its own; it is read again once it changes, a limit it met is raised or
  its converter has a new version.
- Text is found by its words after the first publish and by meaning as its encodings attach, part by part.
- Sync keeps no memory of jobs: stopping, killing or doubling it changes nothing about what is missing. A kill
  costs time only: a file whose records or inner documents were published before it was read to its end is marked in
  the same step and read again, also when an older version of it comes back with its old time, though what is stored
  is not derived again, and a segment with a passage the model has no vector for is encoded again from that passage on.
- Markdown, text and JSON Lines are read inside the engine; anything else is converted before (O7).
- Text is read as UTF-8 or UTF-16 by its byte-order mark; bytes that are no text fail the file, never indexed.
- A record's nested objects become dotted fields and nested lists one value each; a value that still cannot be a
  field is counted, and the report names the first such field of a file, for the first 100 files.
- A sync's report counts added, changed, removed and unchanged in documents, not files; a record file's records
  count one each. A document is removed when it is found no more, also since its file can no longer be read: the
  documents before a sync and those added are those after it and those removed.
- A sync runs one chain of stages over the collection: list, diff, read, convert, index, merge, passages, tokenize and
  encode. Segments are fed to the meaning stages as they are published, the largest first and only as many as the model
  reaches soon, so encoding begins with the first published segment while the words are still indexed, and the small
  ones can be merged before they are encoded. Merges run during the sync and never take a segment whose
  vectors are being attached ([storage.md](storage.md) 2).

## 4. The model

| Part | Rule | State |
|---|---|---|
| Worker | A process of its own that receives token ids and returns vectors, over any byte stream; it never sees text. A worker that does not answer, or whose runtime fails on a batch, is ended and started anew. A call it cannot take (an empty or overlong row, a token its model does not know) is refused and leaves it as it was; a session whose run failed is never used again: the worker loads the model anew, and a reading worker answers every page it holds as failed and takes no more from that caller. Where a run answers not one vector of length one, the session runs the shortest row of the package's reference at once: if that has no vector either, the run has failed. Otherwise the vectors are sent as they are and the engine judges each: a search refuses them, a sync leaves out the passage alone. Scores are treated alike: a pair without a score is sent as it is, and only a run without one score is held against the shortest pair of the reference; the engine then leaves the order of that search as it was, and the worker stays. A batch fed a second time carries a plain control sentence in each call, which tells passages the model has no vector for from a model that is broken: such a sync stops and lets the worker go, so that the next one starts another. A network that reads pages and answers a value that is no number has failed too, and its page is told as failed, never as empty | Built |
| Runtime on an NVIDIA GPU | A TensorRT engine in 16-bit floats, built from the model package on the user's machine and cached: 2.35 times the runtime before it, with vectors equal to the original's [M 6]. Without an engine NVIDIA's RTX provider serves at four fifths of the speed; what it prepared lies beside the package, and the worker clears it and prepares it anew when it is refused (after a driver update, say) | Built (#186, #188) and measured through the worker (#191): 377,695 tokens/s on the engine route, 284,454 on the RTX provider, vectors at cosine .99999 mean [M 6] |
| Size of the engine | An engine holds the memory of the largest batch it is built for, from its load on, whatever it is sent. Several sizes may lie beside one package. At every load the worker asks NVIDIA's driver program how much of the GPU's memory is free and tries the usual size first (32 rows for embedding, 20 pairs for ranking), then the smaller ones from large to small, then larger ones; of one size the one built last. It passes over a size that would leave less than 1 GiB free, since a full GPU spills into the system's memory without an error and is then several times slower. What a size needs is what it was measured at on this GPU, noted beside it as `trial.json`; without that it is reckoned from its rows and tokens as measured for the models sift provides [M 6]. An engine that was passed over for another, with the reason, and what the RTX provider had prepared where it is prepared anew stand on the worker's standard error, which an engine in the background does not keep. Where no size fits, the next slower route is taken, and `status` says why. The models of one engine share one account: a worker is told at its start (`--spare`) what the models will take that are set to run on this GPU and are not loaded yet, each with the engine it would open first, and prefers a size that leaves that free; where none does it takes the smallest that fits, so that no model leaves the GPU over it. Where the driver does not answer, the worker tries every size in the same order and says so on its standard error, which an engine in the background does not keep. The GPU that counts is the one the runtime takes: the first, or the first that `CUDA_VISIBLE_DEVICES` names. Every program that sift starts counts the GPUs as the driver does (`CUDA_DEVICE_ORDER`); one that a person starts on a machine with several GPUs, without that order set, does not ask | Built (#566); setup does not offer this route yet |
| Engines measured from small to large | `sift-model engine --fit` builds the sizes from few rows up to the usual one. Before each it asks what memory is free, and it ends where the next has no room. It tries each engine in a process of its own (`sift-model trial`): what the free memory falls by is what the engine holds, and five runs of the batch it is tuned for are its speed, which a process that has just built an engine would misjudge [M 6]. A trial whose memory is less than half or more than twice what is reckoned is refused, since another program then took or gave back memory in that moment. An engine that runs more than a quarter slower than a smaller one is built once more; if it stays slow, as on a GPU that spills, it is removed and the climb ends. The command can be run again at any time, and `sift-model trial` measures an engine that is there. It measures the engines of a reader and of a describer too: every seat gets a picture of the most pixels and writes 64 words, so that the caches hold what a full batch of large pictures makes them hold. A set of such engines that fits by what was measured is opened before one that does not; where none fits, the one with the smallest need is tried first and none is refused, since a reader on the processor is slower than one that spills. A layout or a line model has one engine and no trial | Built (#566); not yet run on a GPU |
| Runtime elsewhere | ONNX Runtime's CPU provider on the package's 32-bit graph | Measured through the worker (#192): 1,119 tokens/s on 32 threads, vectors at cosine 1.000000, 4.1 s to load [M 6] |
| Telemetry of the runtime | Off: `sift-model` turns it off where it makes the runtime's environment, and on Unix, where the published library sends before that place is reached, it first starts itself anew in the same process with `ORT_DISABLE_TELEMETRY` set, so that no uploader, event or identifier of the machine is made | Built (#492): a worker leaves the home of its user as it was, asserted by a test; that nothing is sent on Windows, where the library only offers events to the system, no test asserts |
| Idle | After five idle minutes the worker ends and the GPU is free. The model's files stay in the system's file cache, and the next call starts the worker again while words answer | Exercised with a model (#192): GPU memory back at its idle baseline after five minutes and the worker gone; the next call answered words in 9 ms saying meaning was loading and meaning was ready 4.2 s later; a fresh server's first call answered words in 63 ms [M 6] |
| Ranking model | A second model in the same worker and runtime; a search's passages go ahead of bulk work | A ranking package is packed in 16 bits and the worker scores pairs on each route (#198); a search is ranked by it inside its deadline and keeps the fused order with a note when it cannot (#199) |
| Reading model | A worker of its own kind: it gets the picture of a page (three bytes a pixel, at most 4,194,304 pixels) and gives the text as the model wrote it, at most 256 KiB, with how it ended: whole, cut at the token bound, or cut in a loop. The greeting has a place for how much memory of the GPU it may take, which nothing sets yet, and its answer names the pages it reads side by side (at most 64) and the longest side it wants. The engine sends that many pages, holds as many again, never more than 64 in all, and refuses what comes beyond. About once a second the worker names the pages at work and their tokens so far, so no clock cuts a page and a silent worker is still found after eleven minutes. A page that nobody waits for any more is taken back: one not sent yet is dropped, and for one at work the worker is told and answers once, which frees the place | The messages, the engine's side and a fake reader are built (#585) a page goes through a real pipe and back, and the engine starts the worker with the packages of the reading model (`--package`, `--layout` and, where its folder holds a line model or a describing model, `--lines` and `--describer`) on the route the settings name, stepping down to a slower one like the other two models (#222, #283) |
| Reading the waiting pages | One thread of the engine, begun by a sync when a reading model is set. It waits until no sync runs, then gives each collection with waiting pages its turn on the one reading worker, in the order of their names. A sync that is asked for calls it back at once: no new page is begun, the sync does not wait for the pages at the model, and the reading goes on after it. Once pages were read, one sync of their collection, asked for by the engine itself, puts them in place, and the wait for pages ends after it. After five minutes a reading pauses for that sync, and gives way to another collection that waits. A reading model set later begins with the next sync. The engine does not end by itself while pages are read; `sift stop` waits at most half a second for them; where the stop left pages of a reading unread, or read and not yet put in place, `sift serve` says in a `note` that `sift sync` goes on with them and ends with success, and a page that was cut off is read again after the next sync. A sync that `sift stop` cuts off ends `sift serve` with success too, and its `note` says that `sift sync` finishes it; where both were cut off, the sync is told | Built (#283): each of these is a scenario of the engine's tests with a fake reading model, and the command line reads scans with a small real one; the share of the GPU's memory is not dealt out yet |
| Model package | A folder named by the hash of its contents: weights for the runtime, the tokenizer, a recipe (prefixes, dimensions kept, how many tokens the model knows) and reference outputs. A store names the package and the dimensions kept, where today it names the weights alone. The packer, a command of the model worker's program written in Rust, writes the graph, pooling included, from the published weights by the recipe of [M 6] and admits a package only if the vectors of both its graphs, in 32 and in 16 bits, match the reference on the CPU; weights that hold a bias sift does not write, and settings that ask for one, are refused; published weights that hold a value that is no finite number are refused with the name of the weight; so is what the graph would leave out without a word: a projection the pooling settings do not state, a second label of a ranking model, a prompt that is no text, that a ranking model names or that sift would put before no text, a sliding window; and so is a model that compares its vectors otherwise than by their angle, or that keeps the end of a text that is too long. The packer writes the two kinds of model the project's packages are made of and nothing else (decided by the owner on 2026-12-23): a bidirectional model of the family qwen3 for embedding and one of the family modernbert for ranking, each pooled by the mean; a model of another family, another pooling or another step is refused with the reason, and the reading model is two packages of kinds of their own, `reading` and `layout`, and a third where there is one, `lines`, which lie side by side in one folder ([interface.md](interface.md) 5). No Python anywhere (decided by the owner on 2026-12-19). Every model that may need a GPU is provided by the project as a finished package on Hugging Face (decided by the owner on 2026-12-20): a user downloads it by name, never packs a model or runs a build tool, and the machine does the one step bound to its GPU; the project publishes no engine bound to a GPU (#277) | Built: the engine and worker read a package folder (#191); a package is fetched by its name (#275, #276, #281) |

**The route** is one setting, written by setup, and the worker runs that route or fails: it never picks one. The
engine picks the next slower one whose libraries lie in the home and says so
([interface.md](interface.md) 6). A route's libraries lie together in one folder of the home, which the
engine puts in front of the search path for libraries of the worker it starts; a worker that is started by hand
with such a folder outside its search path is refused at once with what to set. The libraries are pinned one by one
in `crates/model/src/windows_libraries.rs` and `linux_libraries.rs`: the publisher's package, the byte range of the file in it, its length, its hash
and the GPU generations it serves. They come as published, so sift ships none of them and nothing but the
files a machine needs is fetched.

A model package lies in one of the project's repositories on Hugging Face, one for each package, and is fetched at a
pinned revision, never a branch. The repository holds the package's files as the packer wrote them; the file the RTX
route prepares ahead of time is 1.3 KB beside a 702 MB engine that repeats the weights and serves Windows and Linux
on compute capability 8.6 and later (not the RTX 20 series by default); no engine is
published beside a package (decided by the owner on 2026-12-23, #277) [M 6]. Its model card says what the package is,
names the original model with its licence and notices, says how it was made (sift's version and the source revision),
and lists the package's hash and every file with its size. The chosen models' licences and notices are in
[evidence.md](evidence.md) 15.

**A model is published** in these steps:

1. Its licence allows it, and [evidence.md](evidence.md) 15 says so.
2. `sift-model pack` gives a folder of the same name on Windows and on Linux. If the names differ, the packer has a
   defect and nothing is published.
3. The folder goes up with a model card, the licence and the notices. Every file on the host is compared with the
   folder's, by length and hash, before the repository becomes public.
4. `sift-model entry --package FOLDER --name NAME` prints the entry for the table of provided models
   (`crates/model/src/provided.rs`); the repository, its commit and the licence are filled in by hand. A test holds
   the package's hash against the hashes of the entry's files.
5. On a fresh home, on Windows and on Linux, `sift setup` brings it; a small sync and a
   search by meaning answer. No test does this, as tests use no network.

**How TensorRT is bound** was tested three times on 2026-12-19 [M 6], and the owner chose the first route with
the second as its fallback (decided on 2026-12-19, [AGENTS.md](../AGENTS.md)):

| Route | Measured | Against |
|---|---|---|
| ONNX Runtime through the `ort` crate, running an engine that TensorRT built | 346,000-354,000 tokens/s on real text with equal vectors: the speed of TensorRT alone. No `unsafe` in sift; the same runtime also runs CPUs and other vendors' GPUs, so the forward passes written in the engine and the tensor library can go | The crate is a release candidate (2.0.0-rc.15 of 2026-10-19), kept by one maintainer. No released ONNX Runtime builds that engine itself on TensorRT 10; the correction is merged upstream. Until its release the engine comes from TensorRT's own builder |
| The same with NVIDIA's TensorRT RTX provider, which builds its own engine | 270,000-281,000 tokens/s with equal vectors, 2.8 times the runtime of today | Four fifths of the speed |
| An own thin binding to TensorRT | The speed of the first route, no more | `unsafe` in one crate, a shim in C++ and NVIDIA's SDK at build time; NVIDIA only, so the tensor library stays for everything else |

## 5. Hardware

| Machine | Words | Meaning | State |
|---|---|---|---|
| One NVIDIA GPU | All cores | TensorRT: 1,140 passages/s [M 6] | Measured through the worker: 377,695 tokens/s on the engine route, 284,454 on the RTX provider [M 6] |
| Several GPUs or machines | All cores | One worker per GPU on one queue | O4 |
| No GPU | All cores | A remote worker; or a small model on the CPU, such as bekko a25m: 27 million multiply-adds a token against 201 [M 6] and .736 fused [M 2]; its family's smallest model was the fastest on a CPU in its authors' comparison [2607.25180] | Remote worker built; CPU speed measured through the worker (#192): 1,119 tokens/s on all cores [M 6] |
| Apple GPU | All cores | Through the runtime's provider | Not built |

A collection is encoded by one model: vectors of different models cannot be mixed.

## 6. Across machines

| Part | Rule | State |
|---|---|---|
| Remote worker | `sift-model` listens on an address with a token, a certificate and its key, speaks TLS 1.3 and nothing older or plain, on a loopback address too, for the embedding model, the ranking model or the reading model (`sift model --worker`, `sift ranker --worker`, `sift reader --worker`); the engine tokenizes and sends ids, or sends the picture of a page; for a model that embeds or ranks it needs of the package only the recipe and the tokenizer, which is all that `sift setup` then brings ([interface.md](interface.md) 7). Token ids are text to whoever holds the tokenizer, hence the TLS. The worker reads its certificate and key when it starts: after a renewal it is started anew, and the engine connects again at its next call. The engine checks the worker by the certificate named beside it (`--certificate`), or by its machine's store. A greeting, TLS and token together, has five seconds; 64 callers that greeted are answered at a time and the next is told so; those that have yet to greet have 64 seats of their own, of which a new caller takes the longest held, so that silent connections keep no engine out; only where 512 connections have yet to greet or to close is a new one turned away. A caller that comes while the model loads is told that. Calls run one after another, an urgent one of any caller before the others (how well several engines share a worker: O4): a caller has one place in the line, which is that of the most urgent call it waits for, also when that call comes after others of its own. A call whose time has passed before its turn is refused and not run. A call is read only up to the size the model's most rows and tokens can have, and a caller may have eight calls waiting; a call the route has no memory for is refused by the runtime. A caller that says goodbye is still answered the calls it asked before. A fault of the runtime is told to the caller in one sentence and to the worker's log in full; the log names each refused caller, at most twenty a minute; a caller that takes nothing of an answer for thirty seconds, or asks nothing for fifteen minutes, is dropped. A worker with a reading model reads for one engine at a time, since the pages of several would need a turn between them: a second engine waits twenty seconds for its turn, then is told to ask again when the first has left, and its pages wait. An engine leaves once it has read no page for its idle span (`model.idle_minutes`). An engine is not dropped for sending no page. The worker sends it a sign of life every second, also while one step of the model takes long, and the engine answers each: an end that hears nothing for thirty seconds takes the other for gone. The worker then drops the engine's pages, gives the turn to the next and says so in its log; the engine says that the link fell silent, its pages wait, and it connects again. After a failed run of its model a reading worker loads the model anew for the next engine | Built |
| Remote collection | A home adds a collection of another engine by address, token and name; it is searched and read with the local ones and merged by turns ([retrieval.md](retrieval.md)); a plain `sift sync` leaves one whose token may not sync to the engine that serves it, and says so; homes that mount one another in a ring pass a call on until a door is full (64 calls at once) or its time is up | Built |
| Trust | A token, and TLS 1.3 for the HTTP door on a network and for the engine that calls it ([interface.md](interface.md) 5): the door shows the certificate its operator names, and the caller checks it against the certificate its collection names or the machine's store of trusted certificates. Tokens name the collections they may reach and their right to sync, can be withdrawn without a restart, and are kept as a salted hash. The link to a remote worker is held to the same: TLS 1.3 with the certificate its operator names, checked by the engine, and a token inside it | Built |

## 7. Failure

- A derived file is named by what it holds; a failed or killed step is found missing by the next sync.
- A sync that breaks off on an error of its own publishes no final state and starts no merge: what it did not
  list stays held, and the next sync goes on.
- A file that cannot be read is a catalog row with its reason, tried again when the file changes, its converter has a
  new version or the limit it failed at is raised; a page that could not be drawn, once the drawing of pages has a new
  version. A file inside another at which the convert worker stops costs that file alone
  ([documents.md](documents.md)).
- A worker silent for eleven minutes or with a broken link is ended and started at the next call: one more than the
  ten a worker gives the loading of its model, so that its own end and reason come first. One that could not start is
  tried again after thirty seconds. A worker is silent while it owes an answer and gives none, whoever waits:
  the call that finds it so ends it, also where every search before gave up at its own deadline. A worker started by
  hand for engines elsewhere has no engine to end it: it ends itself once loading its model, or a run of it, has
  lasted ten minutes, of which a sleep of the machine counts as one at most. The call that ends a worker does not wait
  for its process to be gone.
- A worker that answers a batch with a fault of its runtime is ended as well. The sync that fed it waits for the new
  worker and feeds the batch again; a batch that fails three times ends the round, with what is encoded kept.
- A sync whose encoding ended by a fault answers at once: the merges and joins it had held back run after its answer.
- What starts a program also takes its end, which Unix keeps in its table of processes until it is asked for. The
  engine asks for the end of each worker it stops, a bounded number of times. A caller that starts an engine leaves
  that to one thread for each start, which does nothing else.
- A worker ends with its engine: once its input is closed, a call that has not returned within one second no longer
  keeps the process, a load has ten seconds more, and a load that outlasts the ten minutes a worker has for one does
  not keep it either. The process is then cut off on the spot, without closing a runtime that a stuck call is still
  inside of: it ends itself with the exit code 70, or 71 where the model was not loaded in time, which the system
  takes for an end and not for a crash, so that no dump of its memory is written and no report is made. The engine
  reads the code and says which of the two it was. Only where the system refuses that does the process break off as a
  crash. A worker whose calls are all answered closes its model first; where that takes longer than a second it leaves
  without, says nothing of it and ends as sound, or, where its calls ended in a fault, says that fault. This holds
  alike for a worker that embeds, one that ranks and one that reads pages. The end of the input is heard whatever is
  waiting: the engine sends a worker at most eight calls ahead of their answers, the worker holds as many and drops a
  caller that sends more, and what waits beyond that waits in the engine, where a search that gives up takes its call
  back.
- A call says how much time its caller gives it. The worker refuses one whose time has passed before its turn, and it
  looks again before each batch: a ranking of 100 pairs whose search has given up ends with the batch of 20 it is at,
  and the model stays loaded for the next call. A sync gives its batches no such limit.
- Every wait has a deadline and every queue a bound. A deadline is checked before each read; a read in flight is
  not interrupted.
- A damaged file costs only its segment: the search, the read or the sync that meets it leaves it out and goes
  on, the answer says so, and the next sync derives what it held anew ([store.md](store.md)). A search then tries
  again and keeps its first answer where the second, for want of time or by a further fault, lost a hit that the first
  showed or named. While a sync publishes it waits for that only until its deadline.
- A merge checks free space before it writes, and waits when the volume lacks the rewrite plus a tenth
  ([storage.md](storage.md) 2).
