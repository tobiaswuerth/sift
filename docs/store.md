# The files of a home and its stores

As built on 2026-12-18. A home is one folder:

| File | Holds | Written by | Deleted |
|---|---|---|---|
| `sift.toml` | The settings ([interface.md](interface.md) 6): the collections (a folder, or a remote engine's address, token and collection), the models, the agent of another machine and the route of this one, the network door's address with the files of its certificate and key, what is read and the idle spans | A person, and `sift setup`, `add`, `remove`, `move`, `door` through `sift_engine::changes::change`, which changes only the keys that differ (a draft `sift.toml.new` renamed over it) | Never by sift |
| `home.txt` | In the usual home alone, which is `sift4` in the user's data folder: the whole path of the folder where sift keeps its data, where that is another one. Read by every call that is given neither `--home` nor `SIFT4_HOME` | `sift setup`, once the settings of the folder it names are written (a draft `home.txt.new` renamed over it) | By the `sift setup` that takes the usual home again |
| `sift.toml.lock` | Nothing; locked while a command reads, changes and writes `sift.toml` or `tokens.json`, so that two at once lose no change | `sift_engine::changes::change`, `sift_engine::tokens` | Never |
| `tokens.json` | The named tokens: each name's collections, rights, salt and salted hash, never the token's text | `sift token add`, `withdraw` through `sift_engine::tokens`, which alone makes, checks and writes them; `sift remove` takes the removed collection out of every token in the same change, before the configuration is written, and withdraws a token that names no other; so does a change that adds a collection under a name that a token still holds, unless the store of that name was read from the folder that is added, as after the settings were lost (a draft `tokens.json.new` renamed over it) | Never by sift |
| `door.json` | The loopback address and token of the engine that owns the home, and the mark by which a caller knows its door | `sift_serve::host::Host` when it opens, through `sift_engine::door::announce` | By that host when it closes, if the file still names it |
| `unstarted.txt` | Why an engine that a call started could open no door, so that the call says it at once | `sift serve` with `--idle`, as a call starts it, through `sift_engine::door::confide` | By the next call that starts an engine |
| `stores/<name>/` | The store of a collection, as below | The engine | By `sift remove` when no engine holds the home, also of a name that no collection has any more, as after a removal that broke off; a store a running engine keeps from being erased is listed by `status` as held, named by no collection, and `sift add` keeps an existing store whose source is the same and erases one whose source differs |
| `packages/<hash>/` | A model package fetched by its name: every file checked against the hash the list of provided packages gives it before the folder is put in place, and the whole opened by its contents' hash. Where the model runs on another machine's agent, only the recipe and the tokenizer (`package.json`, `tokenizer.json`), each checked against its hash | `sift_fetch::named::shelved`, for `sift setup` | By the fetch that replaces it, once it was altered, or held the recipe and the tokenizer alone, and the new one is whole; a package that no setting names is deleted by hand for the time being |
| `packages/<set>/<hash>/` | The packages of the provided reading model, side by side as the engine finds them, each fetched, checked and replaced like a package of its own, and of each only the recipe (`package.json`) where another machine's agent runs it. `<set>` is the hash over the names of its parts, so a set with another part is another folder; `packages/<set>/.staging/` is to it what `packages/.staging/` is to the others | The same | As `packages/<hash>/`; a set that a later sift provides no more stays while the settings name it, and is deleted by hand after |
| `packages/.staging/<hash>/` | The files of a package as they arrive, each in parts (`<file>.part0`, `.part1`, one for every call that brought bytes) until it is whole and matches its hash; a whole file is hashed again by every call that finds it | The same | Moved to `packages/<hash>/` in one step once every file matches and the folder, checked where it is staged, opens by its contents' hash; a file whose bytes do not match is deleted at once; a package that arrived as it was published and that this version of sift cannot open stays, so that no call fetches it again; what a cut, stalled or too slow connection left stays, and the next call goes on from that byte, and 256 parts are first joined into one (written at the file's own name, then named `<file>.joined` until it takes the place of `.part0`); joining a file from its parts needs room for the file once more, which is counted before the first byte |
| `runtimes/<route>-<hash>/` | The libraries of one GPU route, or for `cpu` the library of ONNX Runtime that every route runs on, with the licence texts they came with; the hash is over the names and hashes of the files it must hold | `sift_fetch::named::shelved`, for `sift setup` | By the next `sift setup` that finds or brings the libraries it needs, where no engine holds the home: every folder that is named like one of these and that no route of this sift's tables names, and where a folder was just brought every other one of its route, so also the libraries for another kind of GPU; the folder of an altered library by the fetch that replaces it |
| `runtimes/.staging/<route>-<hash>/` | Those files as they arrive, each in parts until it is whole and matches its hash, and unpacked before it is put in place | The same | Moved to `runtimes/<route>-<hash>/` in one step once every file matches; what a cut connection left stays for the next call, and the sweep above erases it with the folders it erases unless a fetch holds its lock |
| `runtimes/.staging/<route>-<hash>.lock` | Nothing; locked while one fetch of that folder runs | `sift_store::lock::Lock` | Never |
| `packages/.staging/<hash>.words/` | The recipe and the tokenizer of a package as they arrive, kept apart from what a cut fetch of the whole package left | The same | Moved to `packages/<hash>/` in one step once both match their hashes |
| `packages/.staging/<hash>.lock` | Nothing; locked while one fetch of that package runs, so that two at once do not write the same files | `sift_store::lock::Lock` | Never |
| `LOCK` | Nothing; locked while one engine owns the home | `sift_store::lock::Lock` | Never |

The folder that `sift-model pack` is told to write to, and a package that `sift-model engine` builds for:

| File | Holds | Written by | Deleted |
|---|---|---|---|
| `<hash>/` | A package, put in place in one step once both of its graphs answered its reference | `sift-model pack` | By hand; packing the same model again keeps a whole package, and of a damaged one replaces the files a package lists, and leaves its engines in either case; a package that cannot be read to be compared is left as it is and the run fails |
| `.staging/<n>/` | A package as it is written, for one of at most 16 runs at once | The same | By that run when it ends, also when it fails; what a killed run left, by the next run that takes the place; one that cannot be erased is passed over |
| `.staging/<n>.lock` | Nothing; locked while a run writes in that place | `sift_store::lock::Lock` | Never |
| `<hash>/engines/<gpu>-<version>/<rows>x<tokens>/` | A TensorRT engine for batches of up to that many rows of up to that many tokens, with its context and, as `engine.json`, the record of that size, by which the agent prices it; where several sizes lie side by side, the agent's planner chooses ([engine.md](engine.md) 4) | `sift-model engine`, file by file once all three are whole | By hand; a later build for the same GPU, version and size replaces the three files |
| `<hash>/engines/rtx/<gpu>/<n>/` | What NVIDIA's RTX provider compiled from the package's graphs for GPUs of that name, in the place with the number of the card, one folder for each part (`rows` for a model that embeds or ranks, with the kernels of its searches, and `bulk` with those of its bulk calls; `layout`; `detector`, `recogniser`; `sight`, `prompt`, `step`, `fold`, `stack`, `seat`), each with its context, its engine and the kernels prepared so far; and `prepared.json`, which names every context and engine with its length and hash and every file of kernels that lies there then with its length, and what they were made for: the card with its driver, the libraries, the package and the shapes; and `took_ms`, how long preparing took, by which the planner reckons the next time | A model worker: contexts and engines at the first load, the record once the model has passed its reference check, the kernels when it closes a session: for a model that embeds or ranks once it has prepared its shapes, and for every model when it lets the model go | By a worker, the whole folder, before it prepares it anew: where the record is missing or does not fit, a file of kernels is shorter than recorded, the reference check fails, or a part does not open and was altered. A load that fails for another reason, such as lack of room, leaves it |
| `<hash>/engines/rtx/<gpu>/<n>.lock` | Nothing; locked while a worker holds a model from that place. A worker asks for the place with its card's number and takes another of 16 while that is held | A model worker | Never |
| `<hash>/engines/.building/<n>/` and `<n>.lock` | The same as under `.staging`, for the engine being built | `sift-model engine` | The folder and the lock as above |

The agent's folder, one for a user and machine: `sift4-agent` in the user's data folder, or the one that `SIFT4_AGENT`
names ([engine.md](engine.md) 5):

| File | Holds | Written by | Deleted |
|---|---|---|---|
| `LOCK` | Nothing; locked while one agent holds the folder. An engine, `sift agent --end` or `sift agent --listen` that finds it free takes it for the moment in which it removes the door file a killed agent left | `sift_store::lock::Lock` | Never |
| `agent.token` | The token that every engine greets the agent with, also one of another machine | The first agent of the folder, once (a draft `agent.token.new` renamed over it; a draft that a kill left is removed before the next is written) | Never by sift |
| `agent.door` | Three lines: the loopback address of the running agent, its token, and the address at which it listens for other machines, which is empty where it does not | `sift agent` once it listens, through `sift_agent::door::announce` (a draft `agent.door.new` renamed over it; a draft that a kill left is removed before the next is written) | By that agent when it ends in order. One that a killed agent left is removed by the next engine call or `sift agent --end` that finds `LOCK` free, or by the next agent as it starts |
| `packages/<hash>/` | A model's files: what an engine of another machine uses, read for an engine of this one too while it is here. The setting `agent.packages` names another folder in place of `packages/`, with the same contents | `sift agent`, through `sift_fetch::named::brought`, every file checked as for a home's package before the folder is put in place; or a person by hand, for a model that sift does not provide | Never by sift |
| `packages/.staging/<hash>/` | Those files as they arrive, each in parts until it is whole and matches its hash | The same | Moved to `packages/<hash>/` in one step, as in a home; what a cut fetch left stays, and the next fetch goes on from it |
| `packages/.staging/<hash>.lock` | Nothing; locked while one fetch of that package runs | `sift_store::lock::Lock` | Never |
| `checks/<hash>.check` | The record of a check: that the package in one folder was read whole and its contents hash to its name. It holds the folder's path, the package's name, and for `package.json` and each file it lists the length and the time of its last change; its own name is the hash of that path. A load that finds every length and time as recorded does not read the package whole | The model worker that checked the package, through `sift_model::checks`, in the folder that the agent hands every worker as `--checks`: whole, through a draft of its own, `<hash>.check.<time>.new` with the time its check began, renamed over the record | By a worker: when a load that opened the package fails, for whatever reason, so that the next one reads it whole and says whether it was altered; when a worker writes a record, those whose package's folder is gone or that name none (a draft still empty may be one that another worker is about to write, and is counted), and beyond 64 the ones written longest ago. By the agent, through the same module: when a worker ends while it loads the package, and when the agent, which after its start reads each package whose record is a day old again, while no model works or loads, finds that its contents no longer hash to its name or that it is gone; a package it finds whole has its record written anew, so that it is read at most once a day A draft that a kill left counts and goes like a record |

A check is recorded only where each file was last changed three seconds or more before the check began, since a file
system may keep times no finer than two seconds and its clock may lag a little behind, and only where lengths and times
are still the same after the reading. A file without a time (one that reads as 1970 or earlier) and a package named by a
part of a path, which means another folder from another place, are never recorded. The 64 records are as many as the
models an agent knows. A record sees lengths and times alone: a file replaced by one of the same length and time is not
noticed until the record goes, and on a drive whose clock lags more than those three seconds behind the machine's, a
file that changes in the moment of the check may keep the time it had. A load during which the worker itself ends, by a
crash or a hang, leaves the record: a file damaged with the same length and time that ends the worker is told as altered
only by `sift setup --verify`. The record of a package folder whose path is no text goes as soon as another is written,
since the path it holds names no folder. Any record may be deleted by hand. A fetch,
`sift setup --verify` and the commands of `sift-model` neither use nor write one.

Files written on Unix are readable by their owner only (the stores hold derived copies of private documents, the
configuration and the doors their tokens).

A store is one folder. It holds derived data only: deleting it loses time, never information.

| File | Holds | Written by | Deleted |
|---|---|---|---|
| `MANIFEST-<n>` | One complete state: the format's number, the segments (each with the version of the rules its rows were derived by, its dead-row file and its vector files with their first row and count), the catalog files, the page files, the source, the count of documents, the counts of the pages of all documents (without text, not read, owed to a reading model, read, read in part, refused) with the documents the first three lie in, the files of the held documents, each with the count of what in it still stands, addresses that are held and converted documents alike, the count of all held documents and that of the pages they have to read, the model's key and the next file id; every file it names stands with its length and its footer's checksum (`Imprint` in `sift_store::container`); a mark that the store lacks what a damaged file held; ends in a checksum | `sift_store::publish::publish`, linked into place so that an existing number is never replaced | By the sweep after a later manifest is published and no reader holds this one; when the store is opened all but the newest whole one are swept, except a later-numbered damaged manifest, which keeps its number until a later publish sweeps it; where none is whole nothing is swept until then |
| `DOUBTED` | The names of the files that an engine found damaged, or could not prove whole in time, and that no sync has replaced yet, one a line; a name that the newest manifest does not hold counts for nothing | `sift_index::collection::note_doubts`, as the engine closes, through a draft in `tmp/` | By the next engine that closes with nothing to note |
| `seg/<id>.text` | The text of each content in independent Zstandard frames of up to 64 KiB that span documents, level 3, each recording its content size and bounded in raw size and window (`frames`); a row of 60 bytes per content (`contents`), giving the frame and offset where its lines start; the frames' packed ranges, sizes, checksums and first lines in 28-byte rows (`frame-index`), by which a line finds its frame without a frame before it; blocks and heading titles (`marks`), each with its place and whether a model read or described it; the document's fields (`fields`); the content hashes sorted, with a sparse index and a filter (`by-hash`, `hash-heads`, `hash-sieve`). A text file in any other layout is damaged | `sift_sync` (index stage) through `sift_index::segment`; `sift_index::merge` when segments are merged | By the sweep once no manifest a reader holds names it |
| `seg/<id>.lex` | A row of 36 bytes per passage: content, lines and the passage's key (`rows`), the content of every 128th row (`row-heads`); the places a passage touched (`place-list`, `place-rows`), absent when no passage touched one; which rows hold marked text (`marked-rows`), absent when no row is marked; the word index: terms in front-coded blocks of about 4 KiB with a sparse index (`terms`, `term-heads`), and for each term its rows by range with their impacts (`hits`, `heads`); for each of these entries, in the same order and never parting a range, where the term stands in the passage, as the number of the word it starts at and how many words it spans (`word-places`: differences, one byte for a word up to 63 behind the place before, one byte for an entry without a place), and for every 128th entry the first range that begins there or later, with the offset of its places (`word-place-heads`), so that the places of a few rows are read without the rest and a search that quotes nothing reads neither; both are always there, and a file in which they do not fit the entries is damaged; the passage keys sorted, with a sparse index and a filter (`by-key`, `key-heads`, `key-sieve`). A document's field values are typed columns in the segment's row order; a column holds only the rows that hold its field, in blocks of 128 of them, each with its span of rows, the gaps between its rows where it has any, and its least and most value, so the columns take room for the values held, however many names there are; a directory holds each field's kind, its number of rows and its 64 most frequent values with their counts; no field value is a term | as above | as above |
| `seg/<id>.vec-<part>` | The vectors of a run of the segment's rows: the first row, the count, the width and the layout (`head`), and one 8-bit code per dimension (`codes`). Plain: one sign bit per dimension (`bits`). Clustered, for a complete segment of 8,192 rows or more: a centre per cluster as an 8-bit code (`centres`), where each cluster begins (`starts`), each cluster's rows with two correction terms (`members`) and the sign bits of each row's difference from its centre (`signs`). A row whose codes are all zero is a passage without a vector: it counts as covered, no search by meaning returns it, a file that holds such rows lists them (`blanks`, absent when there is none), and a clustered file holds such rows in clusters of their own, whose centre is all zeros. Such a row is what sift remembers of a passage that was left out: every sync sends those passages to the model again, each alone, and where one gets its vector the sync drops from the manifest the files of its segment from the one that holds that row on and writes them anew, with the vectors of the other rows taken from the state before; a passage that fails again changes no file. From the first such passage a sync meets in a segment on, the files of that segment are written but named by no manifest until the encoding has ended well, then all of them by one; at most 256 a segment, for at most 100 segments | `sift_sync` (its module `attach`), which also deletes the files no manifest names yet when the encoding stops, the sync fails or an earlier file of the segment is lost; those whose manifest could not be written go when the store is opened anew; `sift_index::merge` when segments are merged or a segment's vector files are joined into one | as above |
| `seg/<id>.dead-<v>` | The rows of the segment that no live document refers to, as a bitmap | `sift_sync::publish`; `sift_sync::merge` for rows that died while a merge ran | as above |
| `catalog/<id>` | Documents sorted by path in blocks of 128, with the first path of each block, a filter of the paths (10 bits a path) so that a lookup reads only files that may hold the path, and their content hashes sorted with each row's number: size, change time, content hash (with the converter and its version for a file that holds others), or why reading failed with the converter, its version and the limits it reached (memory, time or both), or that the document is gone; the row `path#` says what was refused inside a file, with the limits at which files were left out of it; a later file's row wins | `sift_sync::publish`, which also folds the newest four files of one size tier into one | as above |
| `pages/<id>` | What a sync noted of the pages of its documents and what a reading model read of them, sorted by content hash: for a document the model that refused a page of it, if one did, how many pages it has, how many are without text and how many could not be read, with the cause of the first, how many pictures a bound left out, how many pages and figures were read, read in part or refused, and how many it owes since it entered without a reading model (`documents`, `document-blocks`); for a page or figure that was read or refused the model and the longest side it was read by, the hash of its picture and how the reading ended, or why it was refused and, where it could be drawn, the hash of the refused picture, or for a page that is owed the hash of the picture whose reading it awaits, with the version of the drawing it was drawn by and the part of the page it takes (`pages`, `page-blocks`); what the models read of a picture, step by step (`readings`, `reading-blocks`, its bytes in `texts`): its outline, which is the layout with the lines, each region and each picture within it, each under the hash of the picture alone, the one identity of all models that take part (the readers) and the step, with how the reading ended or why it was refused; a reading is written once a held document lists its picture or a page of an entered one shows it, never before; an index of the pages by the picture they show (`pictures`, `picture-blocks`); a filter of the hashes of the contents and of the pictures that were read (`sieve`); the counts of all of it (`counts`). A later file's row wins. The rows of a document and of its pages come in the same manifest as the document; what was read of a picture comes with the manifests of the sync, the first of which holds the document | `sift_sync`, through `sift_index::entering` and `sift_store::page_layer::PageLayerWriter`, which also folds the newest four files of one size tier into one, once the words of a sync are published, without the rows of a content that neither a document nor a segment holds and without what was read of a picture that no such content shows and no held document lists (nothing that was read goes while a held document does not know its pictures yet); while the store lacks what a damaged file held, no page file is folded | as above |
| `held/<id>` | Documents that wait for a model to read their pages and that no segment holds in this version. For an address, sorted: the row its file enters with, which is size, change time and content hash and for a file that holds others the converter, or that the address is held no more (`paths`, `path-blocks`), with an index of the addresses by content (`holders`, `holder-blocks`). For a content, once however many files have it: the converter and its version, how many pages it has to read, whether they are still to be drawn or by which version of the drawing, at which longest side and for which readers they were, and where in `texts` the converted document lies, if in this file (`documents`, `document-blocks`); each page or figure with its cause, the part of the page it takes, and that it is still to be drawn, the hash of its picture or why it could not be drawn (`listed`, `listed-blocks`); the converted document as the sync packed it (`texts`), written once: as pages are drawn, later files give the content a small row and those pages alone with their pictures, until one says that all are drawn, and the converted document stays where it lies; an index of the documents by the picture they list (`pictures`, `picture-blocks`). A filter of the addresses and contents, not of the pictures (`sieve`); the counts of rows (`counts`). A later file's row wins; pages drawn by an older version of the drawing count as not drawn once a later file names a newer one. The number of pages counts each page and figure the converter gave a held document to read, also one that is read already or could not be drawn; how many are left the sync counts itself. A document is held by one manifest and entered by one, which carries its catalog row, its rows in a segment and its page rows, and whose catalog row ends the hold. An older version of the document stays in the catalog and its segment until then | `sift_index::entering::write_holds`, for the documents that gathered up to 8 MiB or since the last manifest, and `sift_index::entering::enter`, which names those files as they are and writes the catalog file and, in a file beside it, the rows of the addresses from the same rows; both through `sift_store::hold_layer::HoldLayerWriter`, in a sync that has a reading model. A file that no manifest names goes with the sweep. The newest four files of one size tier fold into one, and so do all from the oldest file on most of whose addresses are held no more; a fold that takes in the oldest file drops the releases, any fold what was released or held anew above it; a fold asks the disk for room first and waits for a later manifest where there is none | as above, and all of them by the manifest that holds no document any more |
| `tmp/<name>` | A file being written, before it is renamed into place | `sift_store::publish::place` and `publish`; the writers of segment files through `Files::create`; `sift_store::layer::LayerWriter` for a catalog layer | Renamed or removed by its writer; what a failed write leaves is removed when the sync ends, what a crash leaves when the store is opened |
| `tmp/<name>.<section>` | A section of a file being written that passed 16 MiB and does not come first in the file | `sift_store::spool::Spool`, for the writer of that file | By the spool once it is poured into the file, or when the write fails; what a failed write leaves is removed when the sync ends, what a crash leaves when the store is opened |
| `tmp/<name>.holdings` | The content index of a catalog layer being written: each document's content hash with its place, in sorted runs of 20 MiB, written run by run whatever the layer's size | `sift_store::layer::LayerWriter`, for the publish that writes the layer | By that writer once the runs are merged into the layer, or when the write fails; what a failed write leaves is removed when the sync ends, what a crash leaves when the store is opened |
| `tmp/<name>.run-<n>` | A run of a clustered vector file being written: its rows' codes, sorted by the cell of the coarse tree they fall in | `sift_index::stream`, for the merge or join that writes the file | By that writer when the file is whole or the write fails; what a failed write leaves is removed when the sync ends, what a crash leaves when the store is opened |
| `<file>.probe` beside any file | Five bytes that show whether a drive that failed to read the file still keeps what is written | `sift_store::disk::Disk` | At once by the same read; one that a crash leaves is taken over by the next read of that file that fails, and in a store and its folders removed by the sweep |
| `LOCK` | Nothing; locked while one process owns the store | `sift_store::lock::Lock` | Never |

Every file but the manifest, `LOCK` and `DOUBTED` is one container: sections in blocks of 64 KiB, each with a checksum,
and a footer that lists them, read with three range reads: its first bytes, its last ones and the list. A section may
lie in blocks of 4 KiB instead, which its entry in the footer says, since a search reads one entry of it at a time:
`rows`, `terms`, `heads`, `place-rows` and `word-place-heads` of a `.lex` file, `contents`, `frame-index`, `marks` and
`fields` of a `.text` file, `rows` and `contents` of a catalog file, `documents`, `pages`, `readings` and `pictures` of
a page file, `paths`, `holders`, `documents`, `listed` and `pictures` of a file of held documents; and the `texts` of
these two, the `word-places` of a `.lex` file and the `members`, `signs` and `codes` of a clustered vector file, whose
ranges alone are read past the block cache. A file is written front to back, 64 KiB at a time, and never held whole in
memory. A published file never changes. The footer's checksum covers every block's checksum, so with the length it
tells one file from any other: the writer hands both to the manifest, and a file is opened only if it is the one the
manifest names. A file of another segment or another store under the right name, or an older copy of it, is refused as
damaged.

A segment's files are read by range: an open segment keeps the sparse indexes and reads rows, terms, lists and frames
as a search needs them, through the collection's block cache (512 MiB). A section that its reader keeps whole (the
sparse indexes, the filters, the centres of the clusters) is read past every cache, 8 MiB at a time, so that no byte of
it is held twice. A merge, a fold and a sync's walk over the catalog read through a cache of 64 MiB of their own, which
reads small blocks 64 KiB ahead. Beside each small block the cache holds some 130 bytes to find it by, which its size
does not count: 3% of the block. An open text file also keeps the frames it decoded last, 512 KiB of text; the newest
it keeps whatever its size, so that the passages of one long line are cut from one decoding.

The container files that are read stay open between reads: `sift_store::disk::Disk` owns the handles, lends each to one
reader at a time and keeps at most 512 that wait. It closes those of a file, and of what lies below a folder, before it
renames or removes it, and keeps none that was open meanwhile; the rest close with the `Disk`. A read that fails on a
kept handle, as after a drive went away and came back, opens the file anew before it fails. A rename or removal that
Windows denies, as it does while another program holds the file, is tried again for up to two seconds and then fails
with the advice to close that program; the sweep, and a spool that was poured or closed, try a removal once and leave
the file to a later sweep.

The sweep runs when a store is opened, after each publish and when a sync has ended, failed or not, its merges included.
Of a store that lost its manifest it clears `tmp/` alone until a state stands that names a file or lacks nothing. It
removes only files under `seg/`, `catalog/`, `pages/`, `held/` and `tmp/` and files named `MANIFEST-*`, and spares what
a manifest still held by a reader names. A sync keeps the state it began with until its words are published and merged;
while it goes on reading pages after that, it keeps of that state the catalog files alone, which it compares a late
document with, and the merged segments, the older page files and the older files of held documents go. After a publish
it also spares what was placed but not yet published, and `tmp/`; it begins once the new state stands, so a sweep that
fails ends the sync with its reason and takes back nothing that was published. When a sync has ended, what it wrote and
no state names goes, drafts included; only while somebody still writes, a step that outlived its sync, a merge or
whoever holds the turn to publish, does that wait for the end of a later sync, or for the next opening, which also
removes what a killed sync had placed. A file that another program holds open is left to the next sweep, without waiting
for it; while that file is a manifest, so are the files it may name. A merge that is not published discards its files in
the same way.

A publish settles each folder it writes into through `Files::settle`: a folder the file system cannot settle fails
the publish with the reason, which the sync report names once, and nothing is written to standard error. A
manifest stands once it is linked into place, whatever fails after that: the collection takes its state as its own,
as whoever opens the store next will, and removes no file of the state before it until the folder is settled. A
draft that a refused publish left in `tmp/` is replaced by the next one.

A sync that is stopped, or whose model fails, publishes what is whole by then: the vectors of the rows that were
encoded and the merge that was being written. Neither changes what a document says, and the next sync goes on from
there.

Segments are merged while a sync runs and after it: eight of one size tier (by live
rows, tiers a factor of eight apart) become one, or two of them where more than 64 segments stand; a segment whose dead rows pass a fifth of it is written again
without them; a segment of 2^24 live rows or more is final. A merge reads and writes in steps, so its memory does
not grow with the segments; only segments whose rows are all encoded, or none, take part, each with its like, so a merge neither loses
nor recomputes vectors. A segment without a row, which holds only texts without a passage, goes along with any
merge of its rules, up to eight at once. Segments derived by different rules are never merged. A merge is
published only if its segments are as they were when it began, but for rows that died meanwhile, which it carries
over as dead. A text without a passage has no row that could be dead, so a merge asks the catalog for it: it leaves
the text out if no document holds it and no file of the running sync rests on it, and is not published but made
again if a document has come to hold the text meanwhile. While the store lacks what a damaged file held it leaves
none out for that, since the catalog may not name every document. The order of the segments in the manifest is their
age, and of the copies of a text the last one counts: so a merged segment takes the place of the newest one that went
into it, and of equal texts without a passage a merge keeps only the newest, also where that one lies in a segment
that does not take part. A sync that finds a text stored already keeps the row it rests on in mind until it ends. While such a
row is dead, because the file that held the text has changed and the one that holds it now is not published yet, no
merge of its segment begins or is published, for it would drop the text; the publish that enters the new file makes
the row live again and frees the segment.

Two merges run at once. Beyond 32 live segments there is one place more for every eight, up to six and to a quarter
of the threads where that is more than two, so that merges keep up with a sync that brings segments faster than two
can join them; as they share the threads with it, the words slow down meanwhile.

The vector files of a segment are joined while its passages are still with the model, within the first two places and
after any merge that is due: as soon as the newest files of one size tier or below hold rows enough for the next tier
together, they become one file. So a row is written at most once for each tier, and a segment holds a dozen or two
files rather than one for each round of the encoding. A segment has one join at a time, and none beside a merge of
it; a file withheld for a passage without a vector takes no part before a manifest names it. Once every row has its
vector, all files of the segment become one, and that one alone is clustered. A join holds back neither the model nor
the report that the words can be searched.

A change of the rules (`RULES` in `sift_index::lex`) keeps the store in service: while any segment holds rows of
older rules, a sync reads every file again, derives its contents into new segments and marks the older copy dead
in the same manifest; a passage whose key is found in an older segment takes that row's sign bits and code and is
not encoded again. There is one format (`FORMAT` in `sift_store::manifest`): a manifest of any other format is
read as far as its number, source and next file id, and opening the collection refuses it with one sentence that
says to delete the store and sync anew; nothing is published over it.

A damaged file costs only what it held; one whose bytes the drive cannot give back, as at a bad sector, is damaged
like one that holds others than its sums say. Where the system's error may also mean that the drive is gone, a file
counts as damaged only if the drive still keeps what is written beside it: a drive that is unplugged for a moment
costs nothing. A segment whose text, word or dead-row file is damaged, gone or not the one the manifest names is left
out. A vector file is left out without its segment, and with it the later vector files of that segment: what stays
covers the segment's rows from the first on without a gap, so the next encoding gives every row after it a vector
again, and until then an answer says how much meaning covers. A manifest names all the rest. One that does not read
back whole is looked for up to three times, also where an older whole one lies beside it, which is the state only
then; if there is no whole one, or if it is gone while files still lie under `seg/`, `catalog/`, `pages/` or `held/`,
the store opens empty and marked as lacking a part: the next sync derives everything anew, and what a model had read
of pages is read again. The files stay until a state of that sync stands, so that a manifest which can be read again
at an opening before it costs nothing. A damaged catalog layer leaves the segments under an empty catalog, and a
damaged page file costs the rows it held; with either the counts of pages start at nothing until the next sync has
counted them anew. A damaged or missing file of held documents takes the older ones along, since a document they hold
may have been released in it; the counts are taken anew from the files that stay, and what the models had read of the
pictures stays in the page files, which are not folded while the store lacks a part. That happens when a store is
opened, where a file is opened up to three times before it counts as damaged, and afterwards whenever a search, a read
or a sync meets such a file: the collection then reads the whole file once more, past every cache, and leaves it out
only if that proves it unusable, so a read that failed once costs nothing. A search or a read gives that ten seconds a
file: a file it cannot read whole in them stays, is noted, and is proven first by the next sync, which takes up to
half an hour for all that are noted. An engine that ends writes the names of the files it noted or left out into
`DOUBTED`, and the first sync of the next one proves them. The search, the read or the sync starts over on what is
left. The caller of a search gets the answer of that second try. It gets the first one only where the second lost a
model, for meaning or for ranking, that the first had, or where the second left a part unread and names fewer hits or
gives only the address of one that the first showed. A search answers and says in `partial` which collection is
searched in part, and a read of a document the lost segment held says the same; neither names the file. `status`, the
report of a sync and the listing of collections for the local caller name it.

The state in memory no longer names the lost files and carries a mark (`lacking`). While it stands, a sync reads every
source again (contents a whole segment still holds are taken from it, the others derived anew), publishes without the
lost files, which the sweep then deletes, and clears the mark once it has seen every source and no further file was
lost meanwhile. What it could not read this time (a file that is locked, a folder that cannot be listed or that holds
no file any more, a convert worker that is away) keeps its documents as they stood; if the store no longer holds the
content of one of them, the mark stays, and the next sync reads every source again. A sync cut short leaves the mark
too, so the next one goes on. A vector file that was left out stays named until every passage of its segment has a
vector again. The report of a sync that started over counts the documents that all its runs together added, changed and
removed, and is otherwise that of the run that completed; it and `status` name up to 100 store files left out as
unusable and derived again, with the count beyond. A state that names a damaged file is still refused when it is
published, and a read that fails for another reason (a deadline, a refusal of the system) costs nothing.
