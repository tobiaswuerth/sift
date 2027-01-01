# Engine

Processes, scheduling, the model runtime, hardware, and what crosses machines. Marks as in
[README.md](README.md).

## 1. Shape

sift is written in Rust [M 11] and runs in four roles, each a process of its own: the engine with its doors, the
agent that holds the models, the model worker and the convert worker ([documents.md](documents.md)). The engine starts
its convert workers and, where none runs, the agent; the agent alone starts model workers (section 5).

- **Separate processes** are required: they keep a crashing driver, a hostile file and the GPU's memory away from
  the engine, and let the agent end a worker to give the GPU back.
- **Three programs, shipped together:** `sift` is the engine with its command line and doors, and as `sift agent` the
  agent; `sift-model` is the model worker; `sift-convert` is the convert worker. The model worker is a program of its
  own (decided by the owner on 2026-12-18), since the GPU build needs its own toolchain, and `sift` stays small and
  starts fast for every call.

Crates are layers, each depending only on earlier ones, enforced by the gate: `core` (no I/O), `plan` (the planner, no
I/O), `store`, `index`, `sched`, `proto`, `start`, `tls`, `reach`, `convert`, `model`, `fetch`, `infer`, `encode`,
`agent`, `sync`, `search`, `engine`, `serve`, `cli`.

## 2. One pool

| Rule | Standing, state | Evidence |
|---|---|---|
| All CPU work runs on one pool with as many threads as cores | Required, built | A sync without a model: 33,000-58,000 passages/s [M 7] |
| A sync is a chain of stages with a queue and its room before each; a free thread takes the stage furthest downstream that has input and room. So the slowest stage draws the threads, and nobody sets a parallelism | Built | One loop for all stages left the GPU 80% busy in sift 3 [M 10] |
| A free thread goes to the sync that has a step ready and the fewest threads in its steps, and among equals to the one served longest ago. So quick steps are not held up by another sync's long ones, and a sync without a thread waits for at most one step begun by each of the others. This counts threads and steps, not time: a running step is never cut short, so where long steps hold every thread, a new sync waits until the first of them ends | Built | The oldest sync was looked at first on every step, and a small one got no thread while a large one had work [#599] |
| A room bounds what is begun, not the queue: a stage begins no unit while the queue behind it weighs its room or more, and what the running units hand on still enters. The queue holds less than the room and what one unit for each thread hands on: 2.25 GiB behind the 256 MiB before the converting, for 32 threads and files of 64 MiB | Built | Computed from the rooms [#599] |
| A chain says how it was stopped: closed with its pool, or broken with the reason, as where a unit is fed to a place without a stage; either ends the wait for it | Built | The driver of a chain whose pool had closed waited for as long as the process lived [#599] |
| Work that splits into pieces (the clustering of a segment's cells) is shared with the pool's idle threads: ranked below every stage, not taken while a search runs, at most 1,024 pieces waiting; the caller works on them too, so it never waits for a thread | Built | The last fold of a first sync of 12.4 million passages clustered its 3.6 million vectors one cell at a time on one core, for seven minutes [#452] |
| Batches are cut by tokens from a window sorted by length, not by count | Cited, built | Batching from measured timings raised throughput by 26-47% [W7147250517] |
| A search runs ahead of bulk work: its work on the pool is taken first, and at the agent its call goes first on its device, behind at most the one call or turn in hand, also where another model has first to make room | Required, built | Searches took 1.8-3.3 s when bulk yielded only inside a model call [M 10]; during a full feed the largest waited 58.9 ms and p95 46.4 ms, down from 158.9 and 69.3 ms [M 7] |
| The agent finds the size of a bulk call by trying it: a model's calls start at the smallest size its loaded form admits, a neighbouring size is tried beside the present one in pairs, and the size moves once the pairs show it to be faster for each unit of work | Required, built | Feeding the GPU only while no request waits holds latency within a few percent of running alone [2611.25091]; with calls cut from a timing table the sync reached 96.0% of the worker alone [M 7]. A route may prepare itself for a shape at its first run; on such a route the worker pads a batch to a ladder of sizes, so that a sync meets few shapes [M 6] |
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
| Worker | A process of its own, started by the agent, one for each group of models on one device: embedding and ranking; layout and lines; reading; describing. It starts empty, and loads and unloads on the agent's orders. It receives token ids and returns vectors or scores, or receives pictures and returns what was read of them; it never sees a document's text. A call it cannot take (an empty or overlong row, a token its model does not know) is refused and leaves the model as it was. A session whose run failed is never used again: the worker puts the model out and says so, and the agent loads it anew where work waits for it. Where a run answers not one vector of length one, the session runs the shortest row of the package's reference at once: if that has no vector either, the run has failed. Otherwise the vectors are sent as they are and the engine judges each: a search refuses them, a sync leaves out the passage alone. Scores are treated alike: a pair without a score is sent as it is, and only a run without one score is held against the shortest pair of the reference; the engine then leaves the order of that search as it was, and the model stays. A batch fed a second time carries a plain control sentence in each call, which tells passages the model has no vector for from a model that is broken: such a sync stops with that reason. A network that reads pages and answers a value that is no number has failed too, and its page is told as failed, never as empty | Built |
| Runtime on an NVIDIA GPU | A TensorRT engine in 16-bit floats, built from the model package on the user's machine by `sift setup`, or by hand with `sift-model engine`, and cached: 2.35 times the runtime before it, with vectors equal to the original's [M 6]. The embedding and the ranking model also run through NVIDIA's RTX provider, at four fifths of the speed, where the libraries folder holds it: beside built engines it is one larger size for the planner to choose, without one it is the card's only form. What it prepared lies beside the package, and the worker clears it and prepares it anew when it is refused (after a driver update, say). A model with no form for a card runs on the processor | Built (#186, #188) and measured through the worker (#191): 377,695 tokens/s on the engine route, 284,454 on the RTX provider, vectors at cosine .99999 mean [M 6] |
| Size of the engine | An engine holds the memory of the largest batch it is built for, from its load on, whatever it is sent, and several sizes may lie beside one package. The agent prices every form of a model for every device from its package, without running it: a built engine at what is reckoned from its rows and tokens as measured for the models sift provides [M 6], or for a page model from the size of its engine's plan files; the processor's graph at the size of its weights. The recipe and the tokenizer of an embedding or a ranking package are read for that once, on a thread of their own, and what the prices need of them is kept as long as the agent knows the model: calls of other models go on meanwhile, those of the new one wait, and an engine that joins later with the same model has neither file read. That reckoning holds until the model has loaded, when what it took is measured (section 5). The planner places them so that a tenth of a card stays free, since a full GPU spills into the system's memory without an error and is then several times slower. The processor's memory is read on Windows, where a tenth of it is kept free in the same way; elsewhere it is not read, so nothing there is held back. Where one reading of it fails, what was last read is kept, as with the cards, and after two failures in a row nothing is held back there either; and where a device's memory is read as another size than before, the planner reckons with the new size from then on and forgets the readings taken under the old one. Every card that NVIDIA's driver program names is used, and each worker is shown one; the program is asked every second, and while it gives no reading the cards last read stay known (section 5 says what is loaded there meanwhile). Where there is no driver program the agent has the processor alone. Every program that sift starts counts the GPUs as the driver does (`CUDA_DEVICE_ORDER`). `status` gives for each model the planner's reason, or the device that could not load it and why | Built; not yet run on several GPUs |
| Building an engine | `sift-model engine --package FOLDER --builder PROGRAM` builds an engine with TensorRT's builder, of the size sift picks for the card. No command measures an engine: the agent reckons what a size holds, learns how fast it is from the calls it runs, builds none and loads what stands beside a package | Built |
| Runtime elsewhere | ONNX Runtime's CPU provider on the package's 32-bit graph | Measured through the worker (#192): 1,119 tokens/s on 32 threads, vectors at cosine 1.000000, 4.1 s to load [M 6] |
| Telemetry of the runtime | Off: `sift-model` turns it off where it makes the runtime's environment, and on Unix, where the published library sends before that place is reached, it first starts itself anew in the same process with `ORT_DISABLE_TELEMETRY` set, so that no uploader, event or identifier of the machine is made | Built (#492): a worker leaves the home of its user as it was, asserted by a test; that nothing is sent on Windows, where the library only offers events to the system, no test asserts |
| Idle | The planner decides when a model leaves: when a card, or on Windows the processor's memory, has less than a tenth free, as much as covers what is missing, or when another model's work is worth more of the memory (never a model of search within its stay, for a sync's work: see Stays in section 5). In a shortage a model that nothing waits for goes first, then one with work, then one that a stay keeps, and last one that a search presses; while a model for a sync's work loads there or is owed its first call, a model of search is not put out for the shortage. A model that has to make room gets no further call and leaves once what it has in hand has ended; a decoder takes no new crop and goes on getting turns until those it holds are answered. While no engine works, a model that nothing waits for leaves, and during a sync it leaves where it weighs less than it was told and waiting work would fit a card had it weighed that; a model of search stays for a span learned from the gaps between this machine's searches, five minutes at first: nothing, five minutes, or as long as a longer gap that was seen. A model that a search has asked for is wanted until it is loaded and has served its first call, at most five minutes (its span, where that is longer) without one. A worker that holds no model is ended. The model's files stay in the system's file cache, and the next call loads it again | Built; loading an embedding model again took 4.2 s (#192) [M 6] |
| Ranking model | A second model in the worker of the embedding model; a search's pairs go ahead of bulk work | A ranking package is packed in 16 bits and the worker scores pairs on each route (#198); a search is ranked by it and keeps the fused order with a note when the model fails (#199) |
| Reading model | The engine sends the picture of a page (three bytes a pixel, at most 4,194,304 pixels) as one call to the layout model, which answers the page's regions with what the line model read there. Pages are sent ahead of need and run in turns, as the crops of a decoder are (section 5, "Pictures ahead"). It cuts the crop of each region that a decoder still has to read, sends one call a crop to the reading model, or for a picture to the describing model where there is one, and joins the page's text. A decoder gives the text as the model wrote it, at most 256 KiB, with how it ended: whole, cut at the token bound, or cut in a loop. Its worker seats as many crops as its engine decodes rows (a graph on the processor: as many as its form's size) and runs them in turns that the agent grants. A page that nobody waits for any more is taken back: a call not yet begun is dropped, and the answer of one at a device is thrown away | Built (#222, #283, #585) |
| Reading pages | A sync reads the pages of its documents itself ([documents.md](documents.md) 3). Where a reading model is set the engine gives it to every sync, also while its packages cannot be used or its agent cannot be reached: then the documents stay held and the sync says why nothing is read. Only without a reading model does a document enter with the text it has. While a sync reads pages, one that is asked for, by whomever, calls the reading back and begins anew: what was read is kept, the folder is listed again, and the report says that the reading was taken up again; whoever waited for the first sync waits on and hears of both: the sums of the pages, what entered of the documents that were held before, what failed as the later one found it, and what either of them passed over, dropped, found very long or lost, each file once. So no second sync of a collection runs beside it, and nothing waits for days behind a reading. Several collections are read side by side, as the agent deals their calls. A reading model that is taken away or replaced calls the reading back as well, with the advice to sync again. The engine does not end by itself while pages are read. A stop calls the reading back and waits at most half a second for it; what it cut off, a sync, pages or both, `sift stop` and `sift serve` say in a `note` with the command that goes on with it, and end with success (`cut_off` in `sift_engine::jobs` judges it for both) | Built (#283, #733): each of these is a scenario of the engine's tests or of the command line's, with a fake reading model, and the command line reads scans with a small real one |
| Model package | A folder named by the hash of its contents: weights for the runtime, the tokenizer, a recipe (prefixes, dimensions kept, how many tokens the model knows) and reference outputs. A store names the package and the dimensions kept, where today it names the weights alone. The packer, a command of the model worker's program written in Rust, writes the graph, pooling included, from the published weights by the recipe of [M 6] and admits a package only if the vectors of both its graphs, in 32 and in 16 bits, match the reference on the CPU; weights that hold a bias sift does not write, and settings that ask for one, are refused; published weights that hold a value that is no finite number are refused with the name of the weight; so is what the graph would leave out without a word: a projection the pooling settings do not state, a second label of a ranking model, a prompt that is no text, that a ranking model names or that sift would put before no text, a sliding window; and so is a model that compares its vectors otherwise than by their angle, or that keeps the end of a text that is too long. The packer writes the two kinds of model the project's packages are made of and nothing else (decided by the owner on 2026-12-23): a bidirectional model of the family qwen3 for embedding and one of the family modernbert for ranking, each pooled by the mean; a model of another family, another pooling or another step is refused with the reason, and the reading model is two packages of kinds of their own, `reading` and `layout`, and a third where there is one, `lines`, which lie side by side in one folder ([interface.md](interface.md) 5). No Python anywhere (decided by the owner on 2026-12-19). Every model that may need a GPU is provided by the project as a finished package on Hugging Face (decided by the owner on 2026-12-20): a user downloads it by name, never packs a model or runs a build tool, and the machine does the one step bound to its GPU; the project publishes no engine bound to a GPU (#277) | Built: the engine and worker read a package folder (#191); a package of any of the six kinds is fetched by its name (#275, #276, #281, #283). The provided reading model is the packages of the four kinds that read pages, one of each, in one folder named by the hashes of its parts, so a set with another part is another folder |

**The route** says what the models run on: TensorRT, the RTX provider or the processor. It is the setting
`runtime.device`, which `sift setup` writes; without it, it is the first GPU route whose libraries lie in the home,
TensorRT before RTX, else the processor ([interface.md](interface.md) 6). A route's libraries lie together in one folder
of the home. An engine that starts the agent passes it that folder and the one of ONNX Runtime, and the agent puts the
first in front of the search path for libraries of every worker it starts. As one agent serves every home, the folders
of the home that started it hold until it ends. A load that the libraries cannot serve fails, and the agent goes on to
the model's next form. The libraries are pinned one by one in `crates/model/src/windows_libraries.rs` and
`linux_libraries.rs`: the publisher's package, the byte range of the file in it, its length, its hash and the GPU
generations it serves. They come as published, so sift ships none of them and nothing but the files a machine needs is
fetched.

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
   defect and nothing is published. A number the packer computes itself (a sine table, a logarithm, a square root)
   is computed by maths written in Rust that is built into the program, the same code on every system, and where it
   is kept in 32 bits it is computed in 64 and rounded once. No function of a system's maths library is called
   while a package is built: those differ in the last bit ([evidence.md](evidence.md) 29).
3. The folder goes up with a model card, the licence and the notices. Every file on the host is compared with the
   folder's, by length and hash, before the repository becomes public.
4. `sift-model entry --package FOLDER --name NAME` prints the entry for the table of provided models, for a package of
   any kind (`crates/model/src/provided.rs`); the repository, its commit and the licence are filled in by hand. A test holds
   the package's hash against the hashes of the entry's files.
5. The repository becomes public before a release of sift holds the entry: `sift setup` fetches without an account, and
   a package it cannot reach leaves every setup unready.
6. On a fresh home, on Windows and on Linux, `sift setup` brings it; a small sync and a search by meaning answer, and
   for a package that reads pages a scan is found by its words. No test does this, as tests use no network.

**How TensorRT is bound** was tested three times on 2026-12-19 [M 6], and the owner chose the first route with
the second as its fallback (decided on 2026-12-19):

| Route | Measured | Against |
|---|---|---|
| ONNX Runtime through the `ort` crate, running an engine that TensorRT built | 346,000-354,000 tokens/s on real text with equal vectors: the speed of TensorRT alone. No `unsafe` in sift; the same runtime also runs CPUs and other vendors' GPUs, so the forward passes written in the engine and the tensor library can go | The crate is a release candidate (2.0.0-rc.15 of 2026-10-19), kept by one maintainer. No released ONNX Runtime builds that engine itself on TensorRT 10; the correction is merged upstream. Until its release the engine comes from TensorRT's own builder |
| The same with NVIDIA's TensorRT RTX provider, which builds its own engine | 270,000-281,000 tokens/s with equal vectors, 2.8 times the runtime of today | Four fifths of the speed |
| An own thin binding to TensorRT | The speed of the first route, no more | `unsafe` in one crate, a shim in C++ and NVIDIA's SDK at build time; NVIDIA only, so the tensor library stays for everything else |

## 5. The agent

One process a user and machine, `sift agent`, holds the models: it starts the model workers, lays each model where the
planner says and passes on the calls of every engine of that user, so that what shares a GPU is decided in one place.

| Part | Rule | State |
|---|---|---|
| Life | An engine that needs a model starts the agent where none answers, and finds it by the door file in the agent's folder ([store.md](store.md)): a loopback address and a token. The folder is `sift4-agent` in the user's data folder, or the one `SIFT4_AGENT` names by its whole path; one agent holds it. The agent ends ten seconds after no engine is joined and no worker lives; one started with `--listen` stays until it is ended. A second `sift agent` for the same folder is refused with the advice to end the running one, and so is `sift agent --listen` where the running one already listens. `sift agent --listen` beside one that does not listen ends it, with every model it holds, says so with what it held and takes its place; its certificate, key and address are read and bound before that, so that an address that cannot be bound is told by name and the running agent stays. `sift agent --end` ends it with every model it holds, also an agent of another release, by its token, and says which models lay where, how many engines were joined and how many calls it cut off. An engine and an agent of different releases refuse each other with the advice to end the agent | Built |
| Check of a package | A load reads every file the package lists and compares the hash of its contents with its name, unless a record in the agent's folder says that this was done and every file has the length and the time it had then. So a package is read whole at its first load, after a file changed, after a load that failed, and at every load where no record can be kept: a file changed less than three seconds before the check or without a time, a folder for the records that cannot be written, more than 64 packages in turn ([store.md](store.md)) | Built |
| Planner | The crate `plan`, without I/O. It is told what waits at every engine, what is read of each device's memory and how long loads and calls took, and says which model lies on which device, at what size, and which leaves. From what lies now it tries one change at a time (a model put on a device, taken off, moved, or put beside another that is resized for it) and takes the best until none is better; a model that a search presses keeps the size it lies at. A reading of a card taken while a model loads does not lower what the card may hold. A model is known by its package, a layout model also by its line model, so engines that use the same share it; a line model that two layout models share in a worker is loaded once | Built |
| A search goes first | A search presses a model while a call of that search waits for it, and, where the model did not lie loaded, from the moment the search asks for it until it is loaded and has served a first call. A pressing model is placed before any other, one with a waiting call first of all. While a search call waits for a model on a device, or loading there, no bulk call and no decoder turn starts on that device, and no model is loaded there for bulk work alone | Built |
| Stays | Within its stay (see Idle) a model of search is not put out for a sync's work, on any device: a search goes before a sync. Work that fits beside it puts out other models or waits for them; work that cannot lie beside it waits until the stay is over, and `status` says so. It is not moved to the processor for that, since the card is still its place; another card with room takes it. Of several copies only the one on the card with most room is kept so. A kept model is not loaded anew at another size for work. A search may put out any model, a kept one last, and puts out none as long as its own load would still be refused | Built; a search every quarter second beside the reading of 70 pages: 88 of 1,474 over 400 ms before, 5 of 2,024 after ([evidence.md](evidence.md), section 37) |
| How plans are compared | Of two plans the better one, in this order, leaves fewer pressing models without an answer; answers them sooner, all counted together; leaves only some of the models that the other leaves unserved; leaves less work over; ends all that waits sooner; puts out fewer models that a stay keeps; and loads fewer models, where neither answer nor end comes later. A change to what lies now counts a time as better only by more than the margin in the table below | Built |
| The processor beside a card | A model may lie on several cards at once, and they serve it side by side. A card is a model's place by default: where one can take the model, with a form that is not given up and that fits what sift's models may hold there, the processor has no place in the plan for it, however long a load on the card once took, since work comes in waves and the processor's cores cut, count and pack what the cards encode, which the planner's reckoning does not hold. The processor takes a model where no card can, where the card was measured to run it slower than the processor was, and while the card is put off for that model after a load that failed there (section 8). A card on which another model loads or leaves is none of these: what it can give is known only once it has settled, so a model that would fit there then waits for that and is planned anew. A load that takes longer than expected is waited for: no second copy is loaded because a first is late. Once the pause after a failed load is over, the card is the model's place again, and the next work or search has it loaded there while the copy on the processor goes on serving. A copy that lies on the processor then leaves once a card's copy lies loaded at the size the plan gives it: with a call in hand it gets no further one and leaves when that has ended, and `status` says that a card serves it. A model that was loaded on the processor before a card took it therefore does not stay there. When the card's copy is lost afterwards, the model is loaded anew, on the card or on the processor, and its calls wait for that load. An engine is told a model's facts anew when a copy lands and when one has left: a call holds as many rows as the smallest loaded form admits | Built; with the copy on the processor left beside the card, a first sync took 208 s where it takes 57 s [M 19] |
| A model's size | The size told by the price list holds until it is measured. The next reading of its device while nothing loads or leaves there is compared with the last such reading, and what was taken replaces the told size; models that landed between the two share it in proportion to their sizes. A reading taken when a model has left the device only ever lowers what the model is taken to weigh: a landing can raise it, and a later reading that the weight cannot hold lowers it again. What is remembered of a model that has left is a guess for the planning: where it is more than the device can give now, all that is free there without sift's own models less the tenth, it is not believed and the told size holds again; a model that left a short device beside others, or was lost there, is asked for with the device to itself whatever weight is remembered, which measures it alone. Two models that each fit a device and outgrow it together are kept apart only by what their landings showed: where one of them grew later, in use, they may be loaded beside each other again. `status` gives as `bytes` the price until the size is measured, and the measured size from then on | Built |
| A reading | A reading counts from the moment it was sampled: one from before the last landing or leaving on its device, or, once the process of a worker that held a model there has ended, from before that end, is passed over; one that is taken in while such a process still ends counts. A reading that the driver program missed carries no sample of the cards, and one in which the processor's memory could not be read none of the processor: what was last read stays known and teaches nothing. After two misses in a row the device is not read any more (row on the cards), and the first reading that comes again is compared with none from before. A card that is read with another name under a number that was known is another card: what lay on the one before is gone with it. While the driver does not answer, `status` tells no free memory of a card | Built |
| A landed model | A model that has just landed for waiting work is not put out for other bulk work before its first call, for at most as long as a load of it has taken there; a search may still take its place. Nor is it loaded there in another size before that call, however long its turn takes to come. A shortage that another program made puts it out at once | Built |
| A copy on another card | A model is planned for no more copies at once than its waiting work makes calls. A call is taken to carry as much as the largest one seen of that model, and before one was seen as many units as its form has rows; a search is one call. A copy that lies on a card counts as serving until it is put out. For a model that embeds or ranks, whose units are tokens, the rows are fewer than a call carries, so its first wave may still be planned for a copy too many | Built |
| Order | A device has one call or one decoder turn in hand. A search's call goes first, and while one waits nothing else starts there (above); else the model whose waiting work is worth most for the time it needs, raised by how long it has waited | Built |
| A load that fails | A load that fails with no other model on the device strikes that form of the model for that device, and the next is tried, unless other programs held more than a tenth of the device when the load began. A load that fails beside another model or beside such programs may only have lacked room: that form is kept, and asked for again once more memory is free there than was then, or with the model alone on the device at the latest. A form refused twice in a row is asked for again only with more memory free than the second time. Where the device's memory cannot be read, what the refused form and the models beside it weigh together is kept as more than the device holds, also after the form has landed alone: models whose weights reach that sum are not loaded together there, one alone always may be. That is forgotten once a reading shows memory taken, the device is told with another total, as much has landed there after all, or a model is named anew for it; the end of a worker's process does not end it, since a refused load ends its own. A load counts as one beside another model where another model lay or loaded on the device at any time while it ran. Only what the runtime itself refused counts as such a failure. Where the worker was ended or ended by itself while it loaded, no form is struck: the model is put off on that device for a pause (section 8). A load that was cut off, since it only waited behind another in its worker, a call took too long or the device left, is ordered again and nothing is held against it. Where another load took too long, a call in hand on a model beside it fails with that as its reason. A reason that lies in the model's files is told once and without a device; where another agent may serve, a sync and a search ask such a call again of it. It goes back to an agent that answered so only when no other may, and where none can, the fault names every agent's reason, each under its agent's name. A machine that holds only what the engine reads of a model says at once that it cannot run it, and starts no worker. `status` names each such device and its reason until the model loads there, the device leaves or the model is named anew, but for a form that waits to be asked for alone, which goes on waiting, of a model whose load waits behind another in its worker it says that, and of a model that is put off on a device it says how the load failed there and after what pause it is tried again; a load that lands on another device leaves them standing. A load that fails from a folder that has since given way to another folder of the same model strikes nothing and waits for no room: the model is loaded anew from the folder that holds now. A form that was struck is offered again when an engine names the model anew, as every engine does when it joins, so `sift stop` or a second `sift setup` tries it again; where another form of the model lies loaded, the planner takes the offer up once that one has left | Built |
| A device that can run a model | A device can run a model where it has a price for the model and for the lines model beside it, where a form is left that was not struck, and where the smallest form left weighs no more than the whole memory of the device less the tenth kept free; memory that cannot be read counts as enough. The price is what is judged there: a weight that was measured rules no device out. Only having been there twice does (next row) | Built |
| A form that did not fit | A form that lay on a device with nothing else of sift's beside it, and left or was lost while the device was short of its tenth, is noted: it is asked for again once the first reading after it left, and what was missing of the tenth, are free together, but never later than what was free before its load is there again. What another model of sift's holds there counts as free, at the size measured for it. For a model that serves no search, what a stay keeps on the device counts as the memory of another program instead: the model is asked for alone beside it, comes back beside it after a shortage, and is noted only where it was short beside nothing else; so it waits out a stay only on a device where it cannot lie beside the kept model. A model is lost to the shortage also where a call of it fails that was sent or at work while the device was short, though a later reading already shows the memory free; such a call is asked again once, and one that is lost so a second time is told as failed with the worker's reason, while the model stays able. From one stay alone a model that grew cannot be told from another program that took memory meanwhile. A reading that shows the form lying there with the tenth free, while nothing loads or leaves, forgets the note, and that the form was to be asked for alone, at once; so does naming the model anew. A second such stay in a row confirms it where no reading of either showed the form leaving the tenth free: the form then needs what was free before this load and what was missing beside it, and where that is more than the whole device, it cannot run there, and the reason says that the device is too small and how to have it tried again. A model that fits when it lands and outgrows the device in use is therefore never confirmed: it serves until it has grown, is put out and is loaded again, and `status` says each time why it left. Other programs that take memory in two stays in a row before the first reading of each still pass for the model's own memory | Built |
| The cards | Before the agent opens its doors it knows the processor and its memory, which are read at once; the driver, which can hang, is asked beside the doors. So whoever asks sees the processor from the first moment on, and until the driver has answered once or missed no model is loaded anywhere, since a card may be the better place. The cards count as read once the driver program has listed them or is found absent, or once it was late or failed twice in a row, and then every reason names what the driver last did, until it answers and brings the cards. Before that the calls of a model that a card may still run wait, and `status` says that the driver has not yet said which cards there are; a model whose files are missing, not fetched or damaged is told so at once. Cards that were listed before stay known when the driver misses an answer, and one miss changes nothing. After two in a row they are not read, and no model is loaded there until the driver answers again: what lies there stays and serves, and may leave; a model that another device can run goes there; one that only a card can run is told as unable with what the driver last did, and takes calls again by itself at the first answer. Nothing is weighed, noted or counted as free on a card that is not read. The processor's memory, once it had been read and then failed twice in a row, counts as enough, as where it can never be read, and `status` says beside the models there that it is not read | Built |
| A model that answers unsoundly | A sync sends a plain sentence, which has a vector in every model, in every call of a batch that runs again. Where no sound vector comes back for it the round ends, and the engine tells every agent to load the model anew: an agent unloads it where it answered a call of that engine since it was loaded, and loads it again when work waits | Built |
| Bounds | 64 engines, 64 models; 128 calls waiting of one engine and 8,192 in all, beyond which a call is answered as crowded and asked again. 64 greetings at once, each within five seconds and 64 KiB; the files of 16 models fetched at once. Orders to a worker wait in a queue, and a worker that takes none for ten seconds is ended; what is told to an engine waits in a queue of 512, beyond which the engine is parted | Built |

**Who waits.** The agent judges after every event what it can answer for a model that lies on no device: one that lies
or loads somewhere, or whose files are being fetched, is served as it stands.

| The model | When | A bulk call | A search | `status` |
|---|---|---|---|---|
| Is awaited | A device can hold it now, its files are fetched, or the cards are not read yet | Waits | Waits; while files are fetched it is answered at once and goes by its words | `waits:` and for what, or `loading` while files are fetched |
| Has no room now | A device could run it but has too little free, and what holds the memory is not sift's | Waits and counts for nothing; nothing is ended | Is put off at once with the reason; the engine asks the other agent it names, if there is one, and else goes by its words | `waits:`, with how much must be free on each device, the tenth among it, and how much is |
| Cannot run | No device can run it: each lacks a price or a form, is too small, was confirmed so, or is a card that the driver no longer answers for | Is answered at once so, with each device's reason; every engine that uses the model is told | The same, and nothing is loaded later for it | The reason |

A search is asked of the agent where the model stands, and so is the wish that comes before it: another agent hears of
the wish only where none that is joined serves the model, so that one search does not load a model twice.

It is told as unable also where no load failed but a device left, was read as smaller or lost its price; once a device
comes, a memory is read as larger, the driver answers again or the model is named anew, it takes calls again. The call `load` waits for a model
that is awaited or has no room no longer than its patience and then answers so; `sift setup` then ends well and says
what the model waits for.

**The numbers the planner starts from.** A first guess gives way to what the agent measures; what is remembered
bounds how far back it looks; a hang rule only finds what is stuck; a guard only ends a fault of the planner's own.

| Number | Value | What it is for | What replaces it, and when |
|---|---|---|---|
| Speed of a model before its first call | Embedding and ranking: 377,695 tokens/s on a built engine, 284,454 on the RTX provider, 1,119 on the processor [M 6]. A page of the layout model: 1/535 s on a card, 1 s on the processor; its line model adds 1/127 s or 2 s. A crop of the reading model: .02 s or 20 s; of the describing model: 1 s or 90 s | First guess: which form and device to plan with | The mean of the measured calls of that size on that device, from its first call on; a change in them drops the older measurements |
| Time of a load before the first | 4 s for embedding and ranking, 6 s for layout and 6 s more for its line model, 10 s for reading, 15 s for describing, each with the time to read, at 256 MiB/s, the bytes that a load reads from the disk: an engine's plan files or a graph's weights, the most that any of its forms reads. What the form will hold in memory does not count | First guess: what a change costs, and the time a load has left | The longest load of that model seen on that device, from its first on, counted from the worker's first sign of it |
| Memory of a form before its load | Reckoned from the package: an engine's rows and tokens, the size of its plan files, or the weights of the processor's graph (section 4) | First guess: what fits beside what | What the readings of the device show was taken, from the first reading after the load landed |
| Size of the first call | The smallest size the loaded form admits | First guess: a bulk call to start from | A neighbouring size, once pairs of calls show it faster for each unit of work |
| Margin by which a plan's time must be better | .1 of the time | First guess: how far the planner's own reckoning is out | The mean of its errors on loads and calls, taken as positive, plus their spread, once two have been seen |
| Stay of a model of search before any search | 5 minutes, also what loading it anew is charged as, in time held | First guess: how long an idle model of search stays | The span that costs least over the gaps between the searches for that model, which counts 5 minutes as one more gap until 64 gaps of that model have been seen. It is nothing, 5 minutes, or as long as a longer gap that was seen, never a span between nothing and 5 minutes: loading it anew is charged as 5 minutes, so a shorter stay is never safe against a pause that the gaps seen do not show (#775). The charge stays |
| Gaps between searches | The last 64 of each model | Remembered: what the stay is learned from | The oldest goes when a new one comes |
| Readings of a device's room, which is what is free with what sift's models hold | 64 of each device | Remembered: a plan counts on the lowest reading within the time the plan takes | A lower reading drops the higher ones before it; when a model's size is measured, the readings since the one it is compared with are forgotten |
| Memory kept free | A tenth of each device whose memory is read | A rule: a full card spills into the system's memory | Nothing |
| Calls an engine sends ahead | 2 of a model that embeds or ranks, 16 pages of the layout model on a GPU and 2 on the processor, and 2 crops for each seat of a decoder, for each device the model lies loaded on | A fixed depth, so that every device has its next call | Nothing |
| Pictures a worker holds | 192 MiB for each model that reads them, and twice as many as it works on side by side | A bound of memory: sixteen of the largest pages | Nothing |
| Silence of a worker | 10 s | Hang rule: a worker that gives no sign while it loads or runs is ended | Nothing |
| Standing still | 30 samples in a row, one a second | Hang rule: a worker whose processes used no processor time while it loads or runs is ended; a disk that spins up or a share that wakes can hold a healthy load still for ten seconds and more. In 39 healthy loads that time never stood still for more than .2 s | Nothing |
| Longest load, longest call or turn | 15 minutes and 10 minutes | Hang rule: a worker that is busy without end is ended. A first load reads and checks the whole package, on the RTX provider it may also compile it, and the longest call, a picture described on the processor, took 90 s | Nothing |
| Pause after a load that failed | 10 s, twice as long after each further one in a row, at most 5 minutes | A place that failed is tried again, ever more rarely | A load that lands there ends the count |
| Runs of a piece of work that failed, or during which the agent on another machine was lost | 3 | Hang rule: a batch that fails three times, or is held at three losses in a row, is given up: it is halved, each part runs alone with one run left, and a passage that fails alone is left out of meaning | Nothing |
| A search's wait for a model that loads | Twice the time the load usually takes there; 45 s for a model that is not loaded | Hang rule: past it the search answers by words and says so, the load goes on | Nothing |
| Changes in one plan | At most 64 | Guard: a plan always ends | Nothing |
| Steps of one reckoning ahead | At most 256 | Guard: reckoning a plan forward always ends | Nothing |
| Pairs of model and device | At most 1,024 on at most 64 devices, with 16 forms each and 16 call sizes | Guard: the planner's state has a bound | Nothing |

**The conversations.** Framed messages over a byte stream: loopback TCP or TLS between engine and agent, standard input
and output between agent and worker. Each begins with the version of the protocol, and another release is refused.

| From, to | What is said |
|---|---|
| Engine to agent | It joins with version, token and name; which package each of its models is; what work waits and what it is worth; whether it works; that a search is about; calls, and the withdrawal of one; that a model answers unsoundly and is to be loaded anew; a question for the state; goodbye; the end of the agent, which by its token also an engine of another release may say: the agent answers it with its state, the number of engines joined and the number of calls in hand and waiting, and then ends |
| Agent to engine | It has joined, with the devices; for each model what calls need: its facts, the size of a call and how many to send ahead; answers, refusals and failures; that a call found it crowded, that it puts a call off for now and why, or that it cannot run the model; a sign every second; the state |
| Agent to worker | A greeting; load a model in a form, or unload it; a call; a turn of a model that reads pictures; goodbye |
| Worker to agent | Its greeting; a model loaded, with its facts (among them how many bytes of pictures it takes ahead), or unloaded; answers, refusals and failures; that a model has a picture ready and waits for a turn, and that a turn is over; a sign every second while anything loads or runs |

A call for vectors or scores of rows of token ids is one launch on a device: the worker does not cut it into batches,
and its answer says how long the launch took, from which the planner has its speeds. A call for the regions of a page or
for the text of a crop holds one picture; its turns are the worker's to choose. The answer of a page says what its own
turns took together, and the crops of a decoder are priced by the turns they shared. `sift-model` without a command is
this worker; its commands `pack`, `entry`, `engine` and `fetch` are run by hand.

**Pictures ahead.** A card that is sent its next page only once it has answered the last one waits for every page. So
pages and crops go to a worker ahead of need, and what it does with them on the processor is done while the card works.

- **The window.** A model that reads pictures says at its load what it takes ahead: how many calls, and how many bytes
  of pictures (192 MiB, sixteen of the largest pages). The layout model takes sixteen pages ahead on a GPU and two on
  the processor, a decoder two crops for each of its seats, and no model more calls than the worker holds for it (256,
  prepared or on its desk; a call beyond them is refused). The agent keeps what it has sent and not heard of again
  within both; a picture that is larger than the whole window goes alone. An answer, a refusal and the loss of the
  worker make room again, so there is no second account of it that could drift.
- **Prepared beside the card.** The worker prepares each picture on a thread of its own, as many at once as the machine
  has cores: a page is brought to the sizes of the two networks that look at it first, the text lines that were found
  are cut out of it, and a crop is brought to the size its decoder sees. The one thread that talks to the card finds
  every picture ready.
- **A turn.** The worker says that a picture is ready, the agent grants a turn when the device is free, and a turn is
  one short piece of work: the lines of one page are read, or one page of small print is looked at closer, or the layout
  of one page is found with a first look for its lines. The page that is furthest goes first. A search is so behind one
  turn at most, and goes before every page that waits.
- **What runs together.** The layout and the lines of a page run in launches of their own, never beside those of another
  page: how many pages or how wide a line shares a launch changes what is found, so a page would come out differently
  with what happened to wait beside it ([evidence.md](evidence.md), section 35). The crops of several pages share a
  decoder's steps ([documents.md](documents.md), "How a sync reads pages").
- **A worker that ended.** Every picture it held goes back to the front of the queue in its order, and each is then tried
  alone, with nothing beside it on that device. So the one that ends the worker is found, and only that one is told as
  failed. Pictures flow side by side again once the last of them is settled.
- **Several devices.** The next picture goes to the device that would be done with it first, by what it holds and by
  what a picture was measured to take there.

## 6. Hardware

| Machine | Words | Meaning | State |
|---|---|---|---|
| One NVIDIA GPU | All cores | TensorRT: 1,140 passages/s [M 6] | Measured through the worker: 377,695 tokens/s on the engine route, 284,454 on the RTX provider [M 6] |
| Several GPUs or machines | All cores | The agent places models on every GPU of its machine; an engine that names an agent elsewhere joins that one and its own and shares its calls between them as each has room | O4: built, not measured |
| No GPU | All cores | An agent on another machine; or a small model on the CPU, such as bekko a25m: 27 million multiply-adds a token against 201 [M 6] and .736 fused [M 2]; its family's smallest model was the fastest on a CPU in its authors' comparison [2607.25180] | Remote agent built; CPU speed measured through the worker (#192): 1,119 tokens/s on all cores [M 6] |
| Apple GPU | All cores | Through the runtime's provider | Not built |

A collection is encoded by one model: vectors of different models cannot be mixed.

## 7. Across machines

| Part | Rule | State |
|---|---|---|
| Remote agent | `sift agent --listen HOST:PORT --certificate FILE --key FILE` answers the engines of other machines beside those of its own, stays until it is ended, and speaks TLS 1.3 and nothing older or plain to them, on a loopback address too. An engine names it by `agent.address` and `agent.certificate` (`sift setup --agent TOKEN@HOST:PORT`, [interface.md](interface.md) 7); the token is the one in the agent's folder. The engine tokenizes and sends ids, or sends the picture of a page; token ids are text to whoever holds the tokenizer, hence the TLS. For a model that embeds or ranks the engine needs of the package only the recipe and the tokenizer, and of the packages of a reading model only the recipes, which is all that `sift setup --agent` brings. A folder that a far engine names is never used: the agent keeps models' files in a folder of its own, `packages` in the agent's folder or the one that `agent.packages` names. A model that a far engine uses and that is not there the agent fetches itself where sift provides it, once however many engines ask. While the files come the model is told as loading, bulk calls wait, and a search answers by words and says why. A model that sift does not provide is put there by hand. An engine of the same machine uses its own folder unless the agent's holds the model. Where an engine names a model that the agent knows with another folder, that folder takes the place of one that can be loaded, or of one that is being fetched, only if it can be loaded on every device that the present one serves. A download that failed is told as the reason the model cannot run while nothing usable lies in its folder; it is tried again when the engine names the model anew, as it does when it joins and on the call `load`, which `sift setup` makes, and files laid there by hand are used the next time the model is named. The RTX provider's form is offered only for a package that holds the graph for cards. `sift setup` runs on the agent's machine once before the agent is started there, and fetches ONNX Runtime. A `sift agent --listen` started by hand takes the folders of ONNX Runtime and of the GPU's libraries from the home of the user who starts it, and from that home's settings (`agent.packages`) where the models' files lie, if not in its own folder. Where no folder of ONNX Runtime is known it says so in one line at its start: its workers then look beside the program, and where the runtime is not there no model loads until `sift setup` has run on that machine and the agent is started anew. The engine keeps its own agent beside the remote one, sends a call to one that can run the model and shares its work between those that can (section 8 says what waits while the remote one is gone); `status` gives of each model the best that any agent tells. The agent reads its certificate and key when it starts: after a renewal it is ended and started anew. The engine checks the agent by the certificate named for it, or by its machine's store. The greeting has five seconds; the agent serves 64 engines at a time and tells the next so; an engine whose link ends, or that sends what cannot be read, is forgotten. The agent sends every engine a sign every second, and an engine that waits for an answer and hears nothing for ten seconds gives the link up | Built |
| Remote collection | A home adds a collection of another engine by address, token and name; it is searched and read with the local ones and merged by turns ([retrieval.md](retrieval.md)); a plain `sift sync` leaves one whose token may not sync to the engine that serves it, and says so; homes that mount one another in a ring pass a call on until a door is full (64 calls at once) | Built |
| Trust | A token, and TLS 1.3 for the HTTP door on a network and for the engine that calls it ([interface.md](interface.md) 5): the door shows the certificate its operator names, and the caller checks it against the certificate its collection names or the machine's store of trusted certificates. Tokens name the collections they may reach and their right to sync, can be withdrawn without a restart, and are kept as a salted hash. The link to a remote agent is held to the same: TLS 1.3 with the certificate its operator names, checked by the engine, and a token inside it | Built |

## 8. Failure

- A derived file is named by what it holds; a failed or killed step is found missing by the next sync.
- A sync that breaks off on an error of its own publishes no final state and starts no merge: what it did not
  list stays held, and the next sync goes on.
- A file that cannot be read is a catalog row with its reason, tried again when the file changes, its converter has a
  new version or the limit it failed at is raised; a page that could not be drawn, once the drawing of pages has a new
  version. A file inside another at which the convert worker stops costs that file alone
  ([documents.md](documents.md)).
- The agent ends a model worker for three reasons and no other: its link broke or it has exited; it gave no sign for
  ten seconds while a model loads or a call or a turn is in hand; or nothing moves, which is that its processes used no
  processor time over thirty samples in a row, one a second, while it had such work. On Windows the reading covers the
  worker and every process under it, on Linux the worker and those of its children that have ended. Where it cannot be
  read, this reason is absent. How long a load usually takes ends nobody. A worker that is busy without end is ended
  after fifteen minutes of one load, counted from the worker's first sign that names the model as loading, or after ten
  minutes of one call or turn.
- After a load whose worker ended, the model is put off on that device: for ten seconds, and twice as long after each
  further failure in a row, up to five minutes. Only the load that was under way is judged; one that waited behind it is
  ordered again at once. While a place is put off it is in no plan, so the processor or another card takes the model.
  Where no other place can take it, its calls are told so with the reason and the pause, a search is answered by words,
  and an engine asks again. When the pause is over the place is there as any other: the next work or search has the
  model loaded there, and until it lands the other copy serves. A load that lands ends the count; an engine that names
  the model anew does not. No place is given up for good.
- When a worker is ended, a call it had in hand alone is told to its engine as failed where the GPU kept its tenth
  free all the while, and pictures it held beside others are each tried alone first (section 5); else it goes back to
  the front of its queue and counts for nothing. The planner starts the worker that is needed next.
- A sync asks a batch that failed again; a batch that fails three times is halved, each half runs alone, and only the
  passage that fails alone is left out as one without a vector is, so the round goes on; every later sync sends such
  a passage once more, alone, with one run. A
  call answered as crowded is asked again and counts for nothing. An engine gives up a link that broke, or that brought
  no sign for ten seconds while it waits for an answer; the calls on it are asked anew, and a join that failed is tried
  again after ten seconds.
- What an agent on another machine would say while it is not joined is not known, so no model counts as one that cannot
  run while the agent that `agent.address` names does not answer. Where this machine's agent cannot run the model, a
  sync and the reading of pages wait for the join, however long it takes, and what waits counts for nothing (a batch or
  a page that such an agent held each time it was lost is given up at the third loss, as below); where it can, the work
  goes on here. `status` and the `note` of a sync's report name the agent that does not answer, a search answers by its
  words at once and says so, and a stop ends the wait and the thread that waited. A change of the models or of the agent
  in the settings ends the round and says which of them changed. A call that was lost with the link to such an agent, or
  could not be sent for it, is asked again and is no failure of the model: each link lost with calls in flight counts
  among the `restarts` of the report, those of passages and those of the pages it reads. Where the same
  batch or the same page was in flight at two losses in a row, `status` and the note say so with the count until it is
  answered, and an answer to the whole of it leaves the count at nothing. At the third loss in a row it is given up as
  what failed three times on a model worker is: a batch is halved until the passage that fails alone is left out, a page is refused once another
  page shows that the model reads, and the reason names the agent and what it held. Where the page that is to show it is
  itself lost at three looks in a row, the reading ends with that reason and no page is blamed. An agent that answers
  and refuses the join (its certificate, the token, another release) is told with its reason and not waited for. One
  that answers and cannot take the engine just now (it serves as many engines as it can, or the link could not be made
  ready) is waited for as one that does not answer is, on this machine too, and told with what it said. What keeps this
  machine from joining (no thread could be started) is told as this machine's and tried again. An engine at rest joins
  such an agent again too, and asks its agents what lies loaded, so that a model that has left counts as held no longer.
- A stop costs the pages that are in flight and none that was read. The engine that ends gives every sync half a second,
  and waits on for one that read pages until what it read lies in its store, as long as that store takes something: it
  gives such a sync up once five seconds went by in which no file of the store was written, renamed or removed.
- A sync whose encoding ended by a fault answers at once: the merges and joins it had held back run after its answer.
- What starts a program also takes its end, which Unix keeps in its table of processes until it is asked for. The
  agent asks for the end of each worker it stops, for a bounded time. A caller that starts an engine leaves that to one
  thread for each start, which does nothing else.
- A worker ends with its agent: once its input is closed, work that has not ended within one second no longer keeps the
  process. It is then cut off on the spot, without closing a runtime that a stuck call is still inside of: it ends
  itself with the exit code 70, which the system takes for an end and not for a crash, so that no dump of its memory
  is written and no report is made. Only where the system refuses that does the process break off as a crash. A thread
  of its own reads the orders, so the end of the input is heard whatever is waiting.
- A call carries no time limit of its caller. A call that nobody waits for is withdrawn: one still queued at the agent
  is dropped, and the answer of one at a device is thrown away.
- Every queue has a bound, and a wait for another process ends where no sign of life comes. A search has no time limit
  of its own: it waits for a model that loads as long as signs come, and its reads carry a deadline that never passes.
- A call through a door has no time limit while the door answers `GET /v1/pulse`, which the caller asks every second
  without a token; a door that takes TLS only does not answer it in plain HTTP. Ten seconds of silence end the call,
  and the caller is told. A far engine's list of collections is waited for two seconds.
- A damaged file costs only its segment: the search, the read or the sync that meets it leaves it out and goes
  on, the answer says so, and the next sync derives what it held anew ([store.md](store.md)). A search then tries
  again and keeps its first answer where the second ran less of its models, or left a part unread and lost a hit that
  the first showed or named. A search or a read gives the proof that a file is damaged ten seconds, also while a sync
  publishes.
- A merge checks free space before it writes, and waits when the volume lacks the rewrite plus a tenth
  ([storage.md](storage.md) 2).
