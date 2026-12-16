# How sift works

How sift stores what it reads and how each search ranks it. The measurements behind these choices are in
[benchmarks.md](benchmarks.md); the code's layout and rules are in [CONTRIBUTING.md](CONTRIBUTING.md).

## Reading and storing

- `sift index` lists a collection's folder and compares each file by modification time and size, so unchanged files cost
  nothing. Documents, PDFs and mails are read in reader processes with a time limit (ten minutes, and a second more for
  every 100 KB), since a converter's native code can crash or hang; a file that does is skipped and reported, and read
  again once it changes. One that hangs is first given once more to another reader, behind the files already described,
  with two minutes and the same second more for every 100 KB, since a reader can be overdue through no fault of its file
  when something held up every reader together; the file is skipped if that try fails too. A reader loads the converter
  for the first document it converts, so that a converter that fails to load refuses only the files that need it, and
  converts all its documents on one event loop, which it closes as it ends, since on Windows each loop leaves a loopback
  port waiting for two minutes once closed, and a loop for each document would use up the ports in a fast index. The
  readers take a next file as they finish and hold at most 64 MB of files at a time (a larger file alone), so that no
  reader waits for the slowest file of others; the indexing process describes each file to them only as a reader is free
  for it. A file that does not fit waits first in line, and a file among the next 999 passes it (only then are more
  files described than there are readers) when it fits beside the files being read and leaves room for the waiting file
  beside the others that passed it, so that the waiting file starts as soon as the files read before it end, and files
  that fit go on being read beside one that hangs; no file passes one larger than 64 MB, which is read alone once the
  files before it end, the other readers waiting meanwhile. What the readers read is written as it comes, in writes of
  at most 1,000 files and 64 MB, and a write also ends once no reader has said anything for a second, so that what
  answered is not held back by documents whose readers hang. Notes are read in the indexing process: the first write
  holds notes before any reader answers, and more are written whenever no reader has an answer ready, so that a slow
  document holds back no note, and an index stopped keeps what it wrote. JSON Lines are read in the indexing process, a
  batch at a time, whatever the file's size, and only the records that changed are stored again.
- Text becomes passages of at most 3,000 characters on line boundaries, preferring headings, each overlapping the one
  before by up to 300.
- Each collection is one SQLite database (a store) in WAL mode: documents and their text, stored once (passages are
  spans of it), front matter, links, the keyword index and the vectors with their codes. A catalog lists the
  collections and the home it was last written in, so that the stores and folders under the home are found where a
  moved or copied home lies, while those elsewhere keep their paths. Ids carry their collection in the high bits (a
  collection's rows start at its id times 2^40), so results of several collections merge as they are.
- One command writes a store at a time, held by a lock file beside it; the documents, their keywords and their links
  change in one transaction, so a search never sees one without the others.

## Keyword search

sift's own index, written in the documents' transaction. Its terms are those of SQLite's `unicode61` tokenizer with
diacritics removed, reproduced exactly as a table of every code point's separators and folds.

- A term's postings hold the passages holding it, how often, and where, compressed. The short lists of a segment lie
  many to a row, a pack of about a page with its terms and their counts at its head; a long list is kept in blocks of
  up to 4,096 passages, and for every 128 consecutive passages it keeps the term's best score there. A changed
  collection gets a new segment, and segments are merged as they accumulate.
- Nothing of the index spans its segments. In how many passages a term occurs is the sum of its segments' counts,
  less what was deleted from them since, which each segment counts until a merge drops it: writing a segment costs
  the same in a large store as in a small one.
- Building a segment and merging segments is the work of a compiled extension written in Rust (`native/`). It splits
  passages into words, sorts them into lists and packs those on all cores; Python hands it the rows of the store and
  stores what it hands back.
- Passages are numbered in a topical order once they have vectors (clusters of clusters of their codes), so a range's
  passages share their words and its best scores are tight bounds. The clustering runs in the compiled extension, on
  all cores. `sift embed` orders a store once the passages given vectors since its last order are more than a fifth
  of all, and `sift index` does for a store left due. Either builds the index of the new order beside the one
  searches read, a batch at a time, and puts it in its place in one transaction: keyword search answers throughout,
  and an order stopped midway is taken up by the next `sift index` or `sift embed`. Eight readers, each on a
  connection of its own, read the passages of a batch ahead while the writer tokenizes and writes, as passages in a
  new order lie scattered over the store. They read the same way when
  `sift index` remakes an index in place that another version of sift, or a SQLite that renders numbers
  differently, wrote; keyword search refuses that store until the remake is done.
- BM25 (k1 1.2, b 0.75) over each passage with its document's title and front-matter values. A query is answered by
  Block-Max Pruning ([Mallia et al. 2024](https://arxiv.org/abs/2405.01117)): the summed best scores of a range bound
  every passage in it, so ranges are scored best bound first until none left can beat the k-th best. Words that
  together cannot reach it are read only where the others bring a passage within reach. In a batch of ranges, each word
  adds its scores to one sum for each passage that holds a word, so a batch costs what its postings hold, not its words
  times its passages; a word read late, and each word of an AND after its rarest, keeps its scores only where a passage
  is still in reach.
- The scoring runs in the compiled extension without holding Python's interpreter lock, so searches running at once
  score side by side. It asks Python only for what the store holds: the blocks and lengths a batch of ranges needs,
  read once a search and kept decoded in the extension's memory, and the documents of the passages it ranks. The home
  process keeps what searches decoded for the next ones, up to 512 MiB, until the collection changes.
- Phrases are bounded by their words, then matched by their positions, each word's read and held once however often
  the phrase names it; a prefix is expanded from the terms of the packs between its bounds, counted no further than
  the most words a search expands. With a time budget, a search stops once it is spent and has found anything,
  returning the best so far marked `partial`.
- Over several collections, terms are weighted by the counts of all of them, as one index would.

## Vectors and semantic search

- The embedding model runs on the GPU (NVIDIA, else Apple) or the CPU, in batches of texts of similar length, in
  bfloat16 where the GPU has it and float32 elsewhere; vectors are stored as fp16. The default models load at a commit
  sift pins, so that later changes to a model's repository change no vector; a store records the model at its
  commit, and `sift embed` refuses to mix models.
- `sift embed` reads 16,384 passages at a time and embeds them longest first, so that a batch's texts are of similar
  length, writing each batch's vectors as soon as it is embedded; a thread cuts the next two batches' words while
  the model runs. On an NVIDIA GPU, with 20,000 passages or more to embed, it first compiles the model with PyTorch
  (Triton's kernels, the whole model as one graph): 20 to 60 seconds, once a process and again after the home
  process let the idle model go, then about twice the passages a second. Queries, single texts and other devices use
  the model as it is. If compiling fails, the model runs as it is too; where the installed Triton is another minor
  release than the one PyTorch's metadata names, sift says which to install.
- Every passage and query reaches the model as text, named so: a model that takes images too would otherwise read
  a text that looks like an image link, a file path or a data URI as that image, and fetch or open it. A store an
  older sift embedded is checked once, by its first `sift embed` (the phase `check`), for passages a model may have
  read so; their vectors are dropped and embedded again, and the meta key `vectors_read_as_text` records the check.
- Each vector's signs, one bit per dimension, are held in memory: 96 bytes for 768 dimensions. A query is compared with
  every code by Hamming distance, without an index to build or tune: the compiled extension scans every code on all
  cores, reading them where they lie. The nearest 10,000 are ranked again by the query's own floats against their bits,
  and the best 1,000 are scored exactly with their vectors. A search for more than 250 hits scores four times as many as
  it asks for, rounded up to a thousand, and shortlists ten times that.
- The home process keeps each store's codes for the searches after, while the same file lies at the store's path. It
  takes the file's device and inode before it opens the store and after: where they differ, or the file is gone, the
  search reads the codes of its snapshot whole and does not keep them, and the codes of a file put in its place later
  are read whole. A file overwritten in place, or one given the device and inode of the file before it (an inode reused,
  or a file system that gives every file the same), is told from it by the counts of its vectors alone: changes, vectors
  written and vectors stored. Where vectors were only added since, each of the three counts grown by as many, it reads
  only the codes of passages that then had none. It lists up to 4,096 passages that waited for a vector below the last
  code held; it reads the codes of the first of those by their ids and every code from the next on, passing over the
  codes held there, and reads as many by id as costs least: a read by id costs about as much as five codes read in
  order. So it reads again at most five codes held for each passage listed, and where more than 4,096 waited, also every
  code held from the 4,097th of them on. It holds them as parts beside the codes it read whole, which are never copied,
  with the ids of their passages in the same parts, each part in the order of its ids; the parts added last are joined
  into one once each before is no larger than those after it, but never into one of more than 64 MiB of codes. So the
  parts stay few, an append copies only the codes and ids of the part it joins, and a read of those added looks only at
  the ids held from where it starts. While they are joined, a store's codes take at most 64 MiB more, plus 16 bytes for
  each passage joined (its id in the new part and its place in the parts joined) and two batches of 65,536 codes as they
  are copied; sorting the ids before that takes 25 bytes a passage. A passage the model failed on costs the search after
  it is embedded its own code and at most five of the codes held after it, and a search while `sift embed` runs from
  scratch reads the codes embedded since the search before, at most the others of the 16,384 passages it is embedding,
  and five more for each passage below them the model failed on, while at most 4,096 of those wait. Once a vector is
  replaced or removed, the next search reads every code again. A copy with the counts of the codes held, or with those
  that adding vectors to them gives, is taken for their file: it is served the codes held, and those read for the
  vectors added, until a vector is replaced or removed, another file lies at the path, the home process starts again, or
  the codes are let go. A read of the codes added keeps the codes held, unless it finds more or fewer codes not held
  than vectors were added, and then reads them whole. A search fixes its snapshot with its first statement, which reads
  the counts of the store's vectors, and takes a ticket right after it, both under a lock of the store held for just
  those two steps, so the tickets of a store's searches run in the order of their snapshots. Codes are held under the
  ticket of the search whose snapshot they were read from, and only a search with a later ticket may replace or extend
  them. One with an earlier ticket keeps nothing: it takes the newest codes, or the codes held just before them, which
  share all their parts but the last joined, where its snapshot is theirs; else it reads only the codes added to either
  since, or reads its own whole, and it waits on no other search of the store. Each that reads its own whole holds that
  copy until it ends: one copy for each that runs at once. One with a later ticket that finds counts neither theirs nor
  theirs with vectors added, as an older copy put over the store in place gives, reads the codes whole and keeps them.
- A filter on front matter is checked for the nearest candidates first, a batch at a time, until enough pass; one that
  lets few through is listed instead.

## Hybrid search, similar documents and results

- **Hybrid search** (`sift query`, and the MCP tool `search` in its default mode): the best 40 keyword and 40
  semantic candidates are reranked together by a cross-encoder, which reads each candidate's title, the front-matter
  values sharing a word with the query (an author, an id), and the passage. A page takes one more than its offset plus
  `k` of each where that reaches the candidates, and twice as many, round by round, while copies of one work collapse
  them to no more than its offset plus `k` works; where that brings in more, the page is ranked anew among them, may
  repeat or skip hits of the pages before, and says so (`ranked_anew`). The query and each candidate reach the
  reranker cut to 8 characters per token it reads (8,192 for 1,024 tokens): prose holds 3 to 4 per token, so the cut
  leaves what it reads as it was, and a long query costs no more than its window.
- **The blend:** a candidate's score is the reranker's plus half its cosine with the query, scaled to the reranker's
  spread over the candidates, so one weight fits any reranker. Candidates whose front matter the query names get the
  best cosine, since the embedding never sees front matter. A reranker alone ranks scientific text worse than the
  embedding ([why](benchmarks.md#why-hybrid-search-blends-in-the-cosine)).
- **Similar documents** (`sift similar`, and the MCP tool `related`): the mean of a document's passage vectors,
  scored as semantic search scores a query. No model runs.
- **Results:** each document once, by its best passage. Documents sharing a DOI are one hit, the best ranked, naming
  the others under `also`. Where passages or copies of one work collapse into fewer than the documents asked for, a
  keyword or hybrid search ranks twice as many, round by round, up to 10,000 passages; one that stops there short of
  them is marked `partial`. Adaptive k keeps the hits before the largest drop in score among the first 90% of the
  gaps, and five more ([Taguchi et al. 2025](https://arxiv.org/abs/2506.08479)).

## Links

Links are read with each Markdown note as written, with their front-matter field and line, and stored with the names
each file answers to (file name, aliases). They resolve when asked, as Obsidian resolves them, so notes can come
and go without the notes linking to them being read again.

## The home process

- `sift serve` holds the models (loaded at the first search that needs them, moved off the GPU after 5 idle minutes)
  and the vectors' codes, and answers MCP, the UI and the CLI's commands. Searches run side by side, and beside an
  index or an embed, whose transactions they read past; only removing or moving a collection waits for the searches
  reading its store.
- The models run one batch at a time. A search's question and its candidates to rerank go before an embed's next
  batch, so a search waits for at most the batch running; while the model compiles, searches run it as it is, and it
  stays on the GPU, however long it was idle, until it is compiled.
- The queries of one MCP `search` call run at the same time, each within the call's budget, and the questions waiting
  to be embedded reach the model in one batch.
- A board keeps the queries in flight, each with its state (queued, searching, waiting on another machine, model work),
  and counts those answered and failed per minute over the last hour, so it holds the same however many come. A thread
  turns it into a snapshot about 4 times a second, with the machines' pings and the jobs, for the panel of `sift serve`
  and for `sift top`; drawing is a pure function of a snapshot.
- A thread pings the connected machines and the worker every 10 seconds, each ping on a connection of its own, and
  keeps for each address how many pings in a row it missed. Searches skip an address that missed the last 2
  ([sharing](sharing.md#what-it-does)); an address no longer connected is forgotten.
- A search reads the rows it needs from a store (exact vectors, the owners of passages, passages, fields and texts)
  ahead, on up to 4 read-only connections of its own at once, then reads them in its own transaction, so results come
  from one snapshot while rows not yet in memory are waited for side by side. Lists of fewer than 16 rows are read
  directly. The home process keeps at most 32 such connections open; a search that finds none free reads as it
  would without them.
- On Linux and macOS, `sift serve` raises its soft limit of open files to 10,240, or to the hard limit if that is
  lower, as many searches at once over many collections hold many store files open.
- It serves on asyncio's selector loop, whose listening socket outlives a failed accept, and keeps at most 384
  connections open: past them it closes each as it is accepted, as the selector on Windows watches at most 512
  sockets. `sift worker` does the same, and raises its limit of open files as `sift serve` does.
- It keeps the embeddings of the last 256 questions and, until anything is written, the results of the last 32
  searches.
- As it starts, it notes the metadata file of the sift it runs, as the record of the install's files names it, and
  looks for that file (one file system call) before each command's answer and each agent's instructions: once an
  update or a removal took it away, it says so there, with the command that stops it. The commands compare no versions
  themselves, as reading their own would cost each about 30 ms. It goes on answering: the update and the restart are
  the user's to do.
- The UI is rendered on the server, page by page, and runs no scripts.
