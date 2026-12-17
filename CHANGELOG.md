# Changelog

All notable changes to sift. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and
versions follow [Semantic Versioning](https://semver.org/). Releases before 2.0 are listed in
[the changelog of 1.15.2](https://github.com/tobiaswuerth/sift/blob/v1.15.2/CHANGELOG.md).

## [Unreleased]

## [3.6.3] - 2026-12-17

### Fixed

- A document on which the converter's native code panics is listed as unreadable, "the converter failed: rust future
  panicked: …", and read again under the next release of sift, as a panic was meant to be. Until now its reader process
  ended with a traceback on the console, another one started for the files after it, and the document was listed as
  one sift failed reading ([#157](https://github.com/tobiaswuerth/sift/issues/157)).

## [3.6.2] - 2026-12-17

Fixes from a review of the whole codebase: requests and answers read within bounds, a command waiting on searches for as
long as it says, front matter read as YAML reads it, and searches, the UI and the home process doing only the work they
show.

### Security

- The UI no longer opens a file that its collection's `.siftignore` leaves out, which it did until the next `sift index`
  dropped it, and opens none of a collection's files while its `.siftignore` cannot be read
  ([#145](https://github.com/tobiaswuerth/sift/issues/145)).
- What other machines and a `SIFT_WORKER` answer is read within bounds: JSON nested deeper than sift reads, holding
  `NaN`, `Infinity`, a key twice, a number of more than 4,300 digits or half a surrogate pair, is refused as unreadable,
  naming who sent it, where it failed the request or the home's whole answer; a worker's answer is read up to about 64
  MiB. Request bodies, the stdio proxy and the worker read JSON by the same rules, and a request naming a field with
  half a surrogate pair is refused, where the home failed writing its refusal
  ([#147](https://github.com/tobiaswuerth/sift/issues/147)).

### Fixed

- A command that needs the home process alone, such as `sift rm` or `sift move` while `sift serve` runs, gives up on
  searches still reading its stores after 300 seconds, as it says, not after about 40 minutes during which every new
  search waited; a job stopped while it waits for another to end, as write jobs do, ends at once, where its client heard
  nothing until the jobs ahead had ended, and says it wrote nothing
  ([#134](https://github.com/tobiaswuerth/sift/issues/134)).
- A ranged filter whose value is text of many brackets is compared as text, where it failed the request; a zero-padded
  value such as `007` is text, not "too large" ([#135](https://github.com/tobiaswuerth/sift/issues/135)).
- `-"phrase"` and `-(group)` in a query are refused as `-word` is, with the `NOT` form as the remedy, where they found
  what they meant to leave out ([#136](https://github.com/tobiaswuerth/sift/issues/136)).
- `sift embed` and `sift embed --reset` skip a collection whose store is out of reach, a drive not connected, and go on
  with the others, as `sift index` does ([#137](https://github.com/tobiaswuerth/sift/issues/137)).
- A store left by a removed or moved collection is deleted only once it is known to be that collection's: one busy now,
  or on a drive not connected, is kept and tried again later, and a file there that is no store of it, another
  collection's or another program's, is left alone, where each was deleted or forgotten. `sift rm` says a store is
  deleted only when no file of it is left, and a store whose folder is gone stays owed, deleted by the next `sift index`
  once the folder is back ([#138](https://github.com/tobiaswuerth/sift/issues/138)).
- Keyword search stops widening at 10,000 passages, as hybrid search does, where a search whose matches fell into fewer
  documents than asked for ranked and read every match; a keyword or hybrid search that stops there short of the
  documents asked for is marked `partial`; a `partial` answer whose page is filled says `more`, as the passages and
  collections it did not read may hold further hits ([#139](https://github.com/tobiaswuerth/sift/issues/139)).
- The UI's reader reads only the lines of the page it shows, not the whole document for each page
  ([#140](https://github.com/tobiaswuerth/sift/issues/140)).
- Front matter: a quoted key (`"title": Foo`) is read without its quotes, a flow list holding a mapping
  (`[{a: 1, b: 2}]`) splits only at its own commas, a value continued on indented lines or begun on the line below its
  key is read whole, a colon in it (`https://example.org`, `10:30`) included, and front matter holding a line no field
  takes is kept as a passage, where such text was in no field and could not be found; a link on a line between a list's
  items is in no field ([#141](https://github.com/tobiaswuerth/sift/issues/141)).
- `sift mentions` looks for a note's title taken from its first heading, as for its file name and aliases
  ([#142](https://github.com/tobiaswuerth/sift/issues/142)).
- A carriage return alone ends a line in a note or text file, so one of old Mac line ends is read as lines, its front
  matter and headings seen; two keys of one nested object of a JSON Lines record that are alike once composed to NFC are
  kept apart, as top-level names are ([#143](https://github.com/tobiaswuerth/sift/issues/143)).
- `sift serve` and `sift worker` forget failed queries, per-minute counts and clients as they go, where a home run with
  `--plain` or by an agent kept them until the panel or `sift top` read them
  ([#144](https://github.com/tobiaswuerth/sift/issues/144)).
- Scans sent to a `SIFT_WORKER` that missed its last 2 pings fail at once, and one already waiting, or stalled sending
  its pages, is given up within a second, as embedding does, where they waited up to 30 minutes
  ([#146](https://github.com/tobiaswuerth/sift/issues/146)).
- `sift connect` refuses a key holding characters sift's keys are not made of, which failed every later request to that
  machine; `similar` and `mentions` of another machine's note wait their budget and 5 seconds more, as a search does,
  not a fixed 30 seconds; a front-matter field nested as deep as a store keeps it, 999 levels, is answered, reranked and
  printed, where it failed every answer holding it ([#147](https://github.com/tobiaswuerth/sift/issues/147)).
- The MCP tool `collections` shows a job's collection and progress to an agent that may see that collection, whatever
  `names` it asked for ([#148](https://github.com/tobiaswuerth/sift/issues/148)).
- `sift links --direction in --depth 2` stops reading backlinks once it has one more than it shows
  ([#149](https://github.com/tobiaswuerth/sift/issues/149)).
- An empty or blank id given to `get`, `similar`, `mentions` or `links` is refused, not read as the working folder;
  `sift --json` without a command answers a JSON usage error; an unknown command is named as one, as written, with the
  nearest ([#150](https://github.com/tobiaswuerth/sift/issues/150)).
- The home's endpoint and token and the keys of a worker and of sharing are synced to disk before they replace the old
  ones, so a power loss leaves the old file or the new one, not an empty one
  ([#154](https://github.com/tobiaswuerth/sift/issues/154)).

## [3.6.1] - 2026-12-16

### Security

- A passage or a query is embedded as text, whatever it says. With a model that takes images, such as
  google/embeddinggemma-2, sentence-transformers took a text that starts with `data:image/`, is a bare link to an
  image, a clip or a sound, or names an existing image file for that medium: sift then fetched the link, opened
  the file or decoded the data while embedding, as a note, a query from an agent or one from a connected machine
  said ([#132](https://github.com/tobiaswuerth/sift/issues/132)).

### Fixed

- A data URI that does not decode no longer stops `sift embed` for every collection after it.
- The first `sift embed` of a store embedded before reads its passages once (the phase `check`) and embeds again,
  as text, those a model may have read as a picture, a clip or a sound; the store records that it did, and later
  embeds skip the scan.

## [3.6.0] - 2026-12-14

Agents reach what connected machines share as people do, a passage that spells one of the model's special
tokens is embedded as its text, and `sift embed` leaves a store in the order that makes keyword search fast.

### Added

- The MCP tool `collections` lists what each connected machine shares, as `laptop:notes`, with its documents,
  passages, embedded passages, front matter fields and links, or why the machine did not answer; it takes such
  names, and the instructions agents get name them too ([#128](https://github.com/tobiaswuerth/sift/issues/128)).
- `similar`, `links` and `mentions`, and the MCP tool `related`, take another machine's ids, such as
  `laptop:notes/a.md`, and are answered there, as `get` is; a collection deactivated here is refused, as one of
  this machine's own is, and stays out of what they find. A machine shares the front matter fields and link counts
  of its collections. A machine on an older sift refuses them, and an older sift still reads what a newer one
  shares.

### Changed

- `sift embed` puts a store in its topical order and remakes its keyword index once the passages given vectors
  since its last order are more than a fifth of all, as only the next `sift index` did
  ([#130](https://github.com/tobiaswuerth/sift/issues/130)). Its output shows the order and the remake as phases
  of their own.

### Fixed

- A passage that spells one of the embedding model's special tokens or media markers, such as `<|image|>` or
  `<|audio|>`, no longer stops `sift embed` ("Found 2 <|image|> tokens in the text but no images were passed"),
  and no longer reaches the model as a control token: the model reads it as text
  ([#129](https://github.com/tobiaswuerth/sift/issues/129)). Vectors made before stay as they are.

## [3.5.0] - 2026-12-14

OCR reads scans about 20 times as fast on a GPU: up to 8 pages at once, each step of all of them in one go, where
sift read one page at a time. On a 24 GB GPU, dense pages went from 4 a minute to about 75. A worker reads the pages
of a scan sent together, and a long scan is read in full up to 500 pages.

### Changed

- Scans are read by [LightOnOCR-3](https://huggingface.co/lightonai/LightOnOCR-3-1B) (1B parameters, Apache-2.0),
  the successor of LightOnOCR-2, built alike; the first scan downloads it. It writes tables as HTML, which sift turns
  into Markdown tables; a table whose cells span rows or columns, which Markdown cannot hold, stays HTML. Scans read
  before keep the text LightOnOCR-2 made of them.
- On a GPU, OCR reads as many pages at once as half its free memory holds, at most 8; on the CPU 2. A page that
  repeats itself is cut where its repetition begins and read again with a repetition penalty, as before.
- A scan is read up to its first 500 pages, not 50, 32 pages at a time, so its pictures need no more memory than
  before. On the CPU, or through a worker of an older sift, it is still read up to its first 50 pages.
- `sift index` sends a worker up to 32 pages of a scan in one request, and the worker reads them together; a worker
  on its CPU takes one at a time, and a worker of an older sift is sent one page a request, as before.

### Added

- A worker's `GET /` says how many pages one `POST /ocr` request may hold, as `ocr_pages`, and `POST /ocr` takes
  `{"pictures": [...]}` and answers their texts in order, `{"texts": [...]}`. A request of one `picture`, as an
  older sift sends, is read as before.

## [3.4.0] - 2026-12-13

A filter on a field that none of a collection's documents holds rules that collection out at once, where the search
read the front matter of every document first: minutes for tens of millions. A store is brought up to date when this
sift first opens it, which reads its documents' front matter once (a few seconds per million documents; a search
meanwhile leaves that collection out with a notice). An older sift still reads and writes it. A store marked
read-only is read as it is, and its collection is ruled out by no field until sift may bring it up to date.

### Changed

- A store keeps the name of every front matter field its documents hold. A filter that needs a field, `=` or a range
  on it, rules a collection out without searching it when none of its documents holds that field, and the answer's
  `left_out` says so for each such collection, naming up to 20 fields its documents hold; `ruled_out` counts it.
  `!=` still lets documents without the field pass, and a collection without documents yet is searched as before.
  Another machine searching the collections this one shares counts those ruled out so among them, without a notice,
  which an older sift would report as a failure.
- The summary under a search says how many collections the filters ruled out, links or fields, not "ruled out by the
  links".
- The example filter in the description of `search` and `related` over MCP is on `created`, not on `year`, which
  agents copied onto collections without that field, and the description says that `collections` names the fields
  each collection holds.

## [3.3.0] - 2026-12-10

`sift serve` and `sift worker` show what they do, live ([#119](https://github.com/tobiaswuerth/sift/issues/119)).
Stores need no upgrade.

### Added

- In a terminal that takes escape sequences, `sift serve` keeps a live panel at its bottom, redrawn in place while
  its log lines scroll above: a dot for each query in flight by its state (searching here, waiting on another machine,
  embedding or reranking, queued, failed), those answered and failed in the last hour, each connected machine and the
  worker by their pings, and the jobs. `sift worker` keeps one too: its model and whether it rests, its work running
  and waiting, and the machines it heard from. `--plain` keeps either to its log lines; redirected, both print as
  before.
- `sift top` draws the same panel for a home process running elsewhere, such as one an agent started, and its
  worker's below it, until Ctrl+C; redirected, it prints them once, and `--json` prints the home's board.
- The worker answers `GET /board`, with its key, with what its panel shows.

## [3.2.0] - 2026-12-10

Searches of other machines wait less for one that does not answer, and `sift serve` knows which ones answer
([#117](https://github.com/tobiaswuerth/sift/issues/117)). Stores need no upgrade.

### Added

- `sift serve` pings each connected machine and its `SIFT_WORKER` every 10 seconds. A machine that has not answered
  the last 2 pings is left out of searches, `get` and `status` at once with a notice that says so, and work for such
  a worker fails at once, instead of each waiting out its timeout; what already waits on it is given up within a
  second. One answered ping is enough to ask it again, and `sift connect` asks a machine whatever its pings said. A
  home answers pings without queueing them behind its searches and without counting them as activity. A machine on
  an older sift counts as answering and is pinged once.

### Changed

- A search waits for another machine at most 30 seconds without `--budget` (it waited 10 seconds to connect and up to
  2 minutes to answer), and gives it a budget of 25 seconds, so a slow machine sends the best it has found in time.
  With `--budget`, it waits the budget and 5 seconds more (10 before). Connecting now counts toward each wait, also
  for `get` and the listing of another machine's collections, which wait 30 seconds in all (`get` waited 60 seconds
  to answer).

## [3.1.1] - 2026-12-10

Fixes found by a review of the whole codebase; stores need no upgrade. Notes and records read before keep the fields
they were read with until their files change; a collection removed and added again is read anew by `sift index`.

### Fixed

- A search of other machines no longer fails as a whole when one of them, or another program at its address, answers
  with no HTTP: that machine is left out with a notice, which names the error without the bytes sent. An answer
  without sift's contract says no home of sift answers there. The CLI says the home process answered what it cannot
  read, and the daily update check keeps the error instead of blaming a timeout, and leaves no file behind.
- An agent's MCP connection and its `collections` tool no longer wait on connected machines, whose statuses neither
  shows: with one of them down, each start waited up to 10 seconds.
- `--links-to` and `--linked-from` look a note up on each machine searched: a search of another machine's collections
  alone no longer fails for a note this machine lacks, one of both leaves this machine's collections out for it, and
  those another machine rules out are counted, where the search said "no collections yet".
- Front matter keeps the quotes a value holds: `title: Say "yes"` and `size: 5"` lost their last quote. The pair
  around a value is dropped, also when it holds apostrophes (`'it's'`), but not when it holds quoted words
  (`"a" and "b"`).
- `--sort=-FIELD` puts values that are no number or date after those that are, as ascending order does, rather than
  first.
- A range written as a date (`created>=2024-06`) passes over values that start with no year, such as `draft` or `7`,
  which compared as text and passed.
- JSON Lines: an `id` that is empty, null or blank no longer hides the `_id` beside it.
- `sift serve --host` and `sift worker --host` answer on an IPv6 address and print it in brackets, as a URL takes it,
  and `::` as the machine's name, answering on its IPv4 addresses too; an address this machine lacks is refused as
  the host, not as the port. The worker takes its port before loading its models.
- `sift serve --stdio` answers a message nested too deep to read, as `/mcp` does, where it gave no answer.
- MCP refuses a request whose id is no string or number, or holds half a surrogate pair, which made the home process
  fail.
- The MCP tool `get` holds an answer to its 100,000 characters, which a line ending just past them exceeded by one.
- `sift index` deletes the store a `sift rm` left in use also when no collection is left.
- `browse` reads `.` in a folder as the folder it is in.
- [Collections on other machines](docs/sharing.md) says how long a search waits for a machine that does not answer:
  10 seconds past `--budget`, or 10 seconds to connect and 2 minutes to answer.
- The gate is written `uv run --locked --only-group gate nox`, as CI runs it, so that a lock `pyproject.toml` has
  outgrown fails locally too.

## [3.1.0] - 2026-12-10

Machines search each other's collections. The catalog gains a table and a column, which this version adds on its
first write; sift 3.0 still reads and writes such a catalog.

### Added

- `sift share NAME ...` lets the machines connected to this home search a collection, as `sift activate` takes one
  into searches; `sift unshare` stops it, and `sift status` shows which are shared.
- `sift serve --host ADDRESS` also answers other machines, over HTTPS on port 8767 (`--share-port`), for the
  collections shared with them, and prints the key to connect with. The certificate and token are kept in
  `SIFT_HOME/sharing`.
- `sift connect NAME ADDRESS` connects to such a machine, once it answered, and `sift disconnect NAME` drops it.
  `sift status` lists each connected machine's collections as `NAME:COLLECTION`, or why it could not ask
  (`machine_unavailable`).
- Every search mode asks the connected machines at once for candidates and ranks them with its own where its models
  run: a hybrid search reranks them all; a semantic search scores another model's passages anew. A machine that does
  not answer is given up within the search's budget, or after 10 seconds to connect. Each hit names its
  machine; `--collection NAME:COLLECTION` searches one collection there, and `deactivate` leaves one out (refusing
  a name that machine does not share).
- `get NAME:ID` reads a document on that machine; `similar`, `links`, `mentions` and `browse` say that such an id
  lies on another machine. A machine out of reach leaves its collections out of a search with a notice.
- Agents search other machines for what those let agents see, through the home process as through the CLI.
- [Collections on other machines](docs/sharing.md) describes it.

## [3.0.1] - 2026-12-09

Fixes of how sift is built and tested; what sift does is that of 3.0.0, and stores need no upgrade.

### Security

- The Rust crate's tests take serde_json 1.0.157, which fixes two advisories (RUSTSEC-2026-0649, RUSTSEC-2026-0650).
  sift itself was not affected: serde_json comes in only through the heap profiler of those tests, and no wheel holds
  it.

### Changed

- The Linux wheels are built in the manylinux_2_28 images of 2026.12.01-1.

## [3.0.0] - 2026-12-09

Scans are read wherever sift's models run: on a GPU if there is one, else on the CPU, or on a `sift worker`, which now
reads scans as well as embedding and reranking for other machines. Two settings change, so this is a major release:
`SIFT_OCR` takes `on` (the default) or `off`, and `SIFT_EMBED_REMOTE` is now `SIFT_WORKER`. The stores need no upgrade:
the next `sift index` reads the scans sift 2 left unread for want of a GPU. Update a worker and the machines using it
together: each refuses a sift of another major version.

### Changed

- **Breaking:** `SIFT_OCR` is `on` or `off`. `auto`, which read scans on a GPU only and skipped them elsewhere, is gone,
  and a command run with it says to set `on` or `off`. `on`, the default, reads scans on a GPU if there is one, else on
  the CPU, where a page takes minutes: `sift index` says so once, and `SIFT_OCR=off` skips scans. A GPU whose memory is
  taken still makes a scan wait for it rather than be read on the CPU.
- **Breaking:** `SIFT_EMBED_REMOTE` is now `SIFT_WORKER`; a command run with the old name says to rename it, and
  `sift worker` prints the new one. Messages about a worker call it `worker`, no longer `embedding remote`.

### Added

- With `SIFT_WORKER` set, `sift index` and `reindex` send the pages of scans to the worker too, one at a time, and read
  none on the machine using it. The worker reads them with its OCR model, on its GPU or else its CPU, on a thread of its
  own so that embedding and reranking go on meanwhile, and lets the model go after 5 idle minutes. A scan it cannot read
  now is read again by the next `sift index`: a page the worker refuses or fails on leaves only its scan for then, and a
  worker out of reach or busy is asked no more until then. The worker protocol gains `POST /ocr`, which takes one page
  as sift pictures it, and `GET /` names the `ocr` model.

### Fixed

- A worker that answered a few bytes at a time was waited on for as long as it went on, as each read had its own wait
  and not the request as a whole. Each request to a worker now ends once its time is up: 10 minutes, or 30 for a page
  of a scan.

## [2.3.0] - 2026-12-03

A second, shorter try for a file whose reader hangs, and a note from a home process that outlived an update:
`sift index` gives a file whose reader came to no end in its time once more to another reader before it gives the file
up, and a home process whose sift was updated or removed since it started says so with every command it answers and to
every agent that connects, with the command that stops it. The stores are those of 2.2, so they need no upgrade. Stop
`sift serve` and start it again after updating, and restart or reconnect the agents that use sift: a home process
started before goes on running the older code, and only one of 2.3.0 or later can tell.

### Added

- A home process whose sift was updated or removed since it started went on answering with the code it started with,
  and nothing said so. It now says so with every command it answers, and to every agent that connects, in the
  instructions it gives, naming its port, its process and the command that stops it. It goes on answering meanwhile
  and does not stop itself: stop it and start `sift serve` again once the update is done.

### Changed

- A file whose reader did not finish in its time (ten minutes, longer for a large file) was given up at once, until
  it changed or the next version of sift, also when something else had held up every reader together. `sift index`
  now gives such a file once more to another reader process, behind the files that wait, with two minutes and the
  same allowance for its size, and gives it up only if that try fails too; what it reports then names both times.

### Fixed

- The instructions an agent gets on connecting named every collection, also where the list ran past the 2,048
  characters clients keep of them, so that a client cut it without a word. The list now ends where it fits and says
  how many more the tool `collections` lists.

## [2.2.1] - 2026-12-03

A security fix, and fixes of what 2.2.0 slowed or left broken: the MCP tool `reindex` no longer reads files outside a
collection's folder, a home process of an older sift that still runs after an update is named with the command that
stops it, a home can be moved or copied with its stores, keyword searches with `NOT` are as fast as in 2.1.0 again, a
quoted phrase's memory no longer grows with its length, and an index of many documents no longer stands still on
Windows. The store layout is that of 2.0, so stores need no upgrade; the catalog gains a record of where its home
lies, which older versions of sift 2 go on reading and writing. Stop `sift serve` and start it again after updating,
and restart or reconnect the agents that use sift: a home process started before goes on running the older code,
without these fixes.

### Security

- The MCP tool `reindex` read any file its user can read. Given an id made of a collection's name and an absolute
  path (`notes/C:/...`, a drive-relative or a UNC path too), it read that file into the collection's store, where
  `search` and `get` answered it to agents: files of collections kept from agents and files in no collection alike.
  MCP takes no token, so every program on the machine could ask. 2.1.0 did the same. An id's path must now stay
  inside its collection's folder by the rules of the system's own paths (no drive, no root, no `.` or `..` step),
  for every tool and command that takes an id. `reindex` also no longer tells whether a file lies outside the
  folder, below a link or a junction, in a hidden or ignored folder, or under a name `.siftignore` leaves out: it
  answers such a path the same without looking. Run `sift index` once after updating: it drops any document that
  was read from outside its collection's folder.
- The MCP tool `collections` showed agents how far a job on a collection kept from them had got, so an agent could
  watch such a collection being indexed file by file. Agents now see neither the collection nor the count of such a
  job.

### Fixed

- Keyword searches with `NOT`, and nested ones over common words, were slower in 2.2.0 than in 2.1.0: `a b c NOT d`
  about twice over a million passages, hundreds of nested clauses up to thirty times. The scoring 2.2.0 brought
  looked each passage up by a search over the whole rest of a list, and copied a word's passages for every place a
  query names the word. It now steps forward from the place last found and copies nothing. Over a synthetic store
  of a million passages, with the same hits: `NOT` queries 0.12 to 0.20 s (2.2.0: 0.23 to 0.52 s; 2.1.0: 0.14 to
  0.22 s), 300 pairs `(a AND b) OR ...` 0.7 s (4.2 s; 2.7 s), an OR of 1,000 common words 1.4 s (2.0 s; 30 s).
  Hundreds of clauses `(a NOT b) OR ...` over the commonest words stay about three times slower than in 2.1.0 (200
  of them: 1.2 s against 0.4 s).
- A quoted phrase that names common words many times needed memory in proportion to its length, and nothing bounded
  it: `"a b a b ..."` of two common words took 8.7 GB at 100 words and 22 GB at 300 over a million passages, and one
  call of an agent may carry 20 queries. 2.1.0 did the same. A phrase's words are now read and held once each,
  however often the phrase names them: such a phrase takes 2.0 GB at any length, what its two words' own lists
  take, with the same answers.
- On Linux and macOS, a catalog or a store that sift had read while its file was read-only could not be written
  once the file was made writable again: SQLite gives its log files (`-wal`, `-shm`) the file's permissions when it
  makes them, they were left read-only, and sift said the catalog "cannot be written" and to see that the file is
  not read-only, which it no longer was. A database opened for writing now gives its log files its own
  permissions.
- On Windows, an index that converted many documents could stand still for ten minutes and then skip files until
  the next release. Each converted document (a web page, an office file, a PDF, a mail's HTML body, an attachment)
  opened an event loop of its own, which on Windows leaves a network port unusable for about two minutes. Past
  about 15,000 documents within two minutes the ports ran out: every reader process hung, the files then in the
  readers were given up as "its reader came to no end", and other programs' connections failed meanwhile. A reader
  process now converts all its documents on one event loop. The files skipped so are read again by the next
  `sift index` with this version.
- After an update to 2.2.0, a home process of the older sift that was still running, as the one that
  `sift serve --stdio` starts for agents is until it has been idle for 15 minutes, made every command fail without
  naming the process to stop; `sift serve` then said that commands "are sent to it as they are"; and the new
  `sift serve --stdio` and `sift ui` went on using the older process, which so never left and kept the update from
  agents. All four now refuse such a home process alike, naming its port, its process and the command that stops it
  (`taskkill -PID N -F` on Windows, `kill N` elsewhere), and `sift serve --stdio` passes it nothing and starts a home
  process of its own once the older one has left. After updating, restart or reconnect the agents that use sift.
- A copy of a home went on using the stores of the original: `sift index` in the copy wrote them, and `sift rm` and
  `sift move` there deleted or moved them. A home moved to another folder, disk or drive letter could not use the
  stores in its own `collections/`, and no command repaired that. The catalog now records where its home lies, and
  what it names under the home (the stores, and the folders of collections kept there) goes where the home goes;
  stores and folders elsewhere stay, so a copy shares those. This holds once this version has opened the home
  where it lies: run any command, such as `sift status`, on a home before moving or copying it. Older versions of
  sift 2 go on reading and writing such a catalog.

## [2.2.0] - 2026-12-02

Keyword searches of many words several times faster, and searches beside indexing and embedding: `sift serve` reads
only the codes added since its last search and lets searches go between an embed's batches, `sift index` keeps its
readers busy beside slow and hung files, web pages in other encodings than UTF-8 keep their letters, and `sift serve`
and `sift worker` stay up under many idle connections. The store layout is that of 2.0, so stores need no upgrade;
start `sift serve` again after upgrading.

### Security

- The MCP tool `collections`, asked for unresolved links, listed those of collections kept from agents
  (`sift add --no-agents`), with the ids of the notes that hold them. It now lists those of the collections agents
  may see, and refuses to name the others, as every other tool does.
- `sift serve` and `sift worker` no longer end on Windows when many idle connections are open: asyncio's selector
  there watches at most 512 sockets, and about 512 idle connections, which need no token, ended either server. Both
  now keep at most 384 connections open and close those past them at once. The worker closes a connection that has
  not finished TLS within 5 seconds (asyncio waited 60), refuses a request without its token on every path and closes
  the connection after the refusal, and gives up on a close the other machine does not answer after 5 seconds
  (asyncio waited 30); `sift serve` also closes a connection whose command it refuses for want of the token. A
  connection without the token thus holds a place in the worker for at most about 20 seconds. This does not stop a
  flood: from about 5 such connections a second the worker answers some requests that it is busy, and from about 7
  every one. Let only your own network reach the worker. On Linux and macOS, `sift worker` raises its soft limit of
  open files as `sift serve` does.

### Added

- A hybrid page that reaches past the candidates says that it is ranked anew among more and may repeat or skip
  results of the pages before, and how to page consistently: in a note on the command line and in the answer of the
  MCP tool `search`, and as `ranked_anew` in the JSON answer.

### Fixed

- A fault of sift itself in keyword search was reported as a damaged keyword index, with the advice to remove the
  collection and index it again. Only a damaged index is reported so now; a fault of sift is an `internal` error to
  report.
- For a keyword that starts with `-`, the advice was to write `NOT word`, which sift then refused when no word stood
  before `NOT`. It now gives a query sift reads that leaves the word out, such as `contract NOT word`, wherever sift
  can leave it out. The keyword syntax in the usage guide also says that words side by side bind closer than `NOT`:
  `a NOT b c` leaves out what holds both b and c.
- `sift import` run again over a home of sift 1.x that names its stores by another path to them (through a
  symbolic link, a junction, a mapped drive or a short name) refused each collection as one of that name that was
  not imported from there. It now goes on where it stopped.
- `sift move` to a place where a log, shared memory or journal of SQLite already lay (`NAME.sqlite-wal`, `-shm`,
  `-journal`), left, say, by a database whose main file alone was deleted, said moved, and SQLite then read that
  file into the moved store: its documents were lost. A move now refuses such a place before anything moves, naming
  the file, as it refuses a place where a store lies.
- A very long query, or a passage with long front-matter values, stalled a search or a `sift worker` for seconds
  while the reranker read it, and every other search of the process with it. The query and each passage now reach
  the reranker cut to 8 characters per token it reads (8,192 for 1,024 tokens), which leaves what it reads of prose
  as it was.
- In `sift serve`, a search waited while an embed ran: for a whole call of 1,024 passages (about 2 s on a GPU, and
  minutes on the CPU), and for 20 to 60 s while the model compiled. Its question and its reranking now go between
  the embed's batches, and while the model compiles, searches run it as it is.
- Web pages (`.html`, `.htm`) saved in Windows-1252, Latin-1 or another encoding than UTF-8 keep their accented
  letters ("Müller" no longer becomes "M�ller"), and pages saved as UTF-16 with a byte order mark are read instead of
  turning into garbage. A page is read by its byte order mark, else as UTF-8 where its bytes are UTF-8, else in the
  encoding its `<meta charset>` or `<meta http-equiv="Content-Type">` names in its first 1,024 bytes, as browsers do,
  else as any text file. An attached web page goes by the charset its part of the mail names before its meta, unless
  the part names UTF-8 or US-ASCII, as many mailers name every part. An attached web page or text file in UTF-16
  without a byte order mark, its part naming UTF-16, is read in UTF-16 rather than as UTF-8 full of NULs. Pages and
  mails indexed before are read again once they change: touch them, or remove the collection and add it again.
- A mail whose part names a charset holding a NUL character, as `charset="utf-8\0"` does, was reported unreadable,
  its body and attachments with it. Such a name now says nothing, and the mail is read.
- The text of a mail part named UTF-8 that starts with a byte order mark no longer starts with that mark.
- The help and the guides said that a hybrid search takes `k` candidates of each kind when `k` is larger than
  `--candidates`, and that pages follow each other. A page whose offset plus `k` reaches the candidates in fact takes
  one more than that, reranked anew, so it may repeat or skip hits of the pages before; they now say so, and that
  `--candidates` above the deepest offset plus `k` pages consistently.

### Changed

- The command line asks for a home process of sift 2.1.0 or older to be started again with this sift, as such a
  process cannot say when a hybrid page is ranked anew. Older command lines go on working with a newer home process.
- `sift index` keeps its reader processes busy. They read documents a batch at a time, so each batch waited for its
  slowest file. The readers now take the next file as they finish, holding at most 64 MB of files at a time; smaller
  files pass one that waits for room, which starts as soon as the files before it end, and a document over 64 MB is
  still read alone, the other readers waiting. What they read is written as it comes, the notes first, so a hung
  document no longer holds back the notes, the documents read beside it or the progress shown. On a Windows desktop
  with 32 CPU threads and 30 readers, 3,000 notes and 40 documents of which one hangs past its limit of 30 s are kept
  but that one in 13 to 19 s instead of 51 to 56 s, 40 documents of half a second take 3.0 s instead of 3.8 s, and 40
  of 33 MiB take 20.5 s, as before.
- `sift index` reads files in pieces of 64 KiB instead of 1 MiB. On Windows, indexing many small notes takes about
  half as long (20,000 notes of 1.4 KB: 24 s before, 12 to 14 s now); large files read as fast as before.
- A semantic or hybrid search whose nearest passages fall in few documents, as in collections of long PDFs or books,
  no longer counts every embedded document of the collections searched, which took about half a second a search
  over 5 million passages.
- A keyword search of many words, such as a long OR or a question pasted without operators, held a score for every
  word and passage of each batch it scored. It now keeps of each word only the passages within reach of the results:
  over a synthetic store of a million passages on a desktop with 32 CPU threads, an OR of 1,000 common words took
  about 30 s and 5 GB and now takes 3 s and 1 GB, and a 200-word question took 6 s and 1.3 GB and now 1.5 s and
  0.7 GB, with the same hits.
- `sift serve` no longer reads every code of a collection again after each batch of `sift embed` or each index that
  adds vectors, about 30 s at 30 million passages: a search reads only the codes of passages embedded since, and at
  most five held codes for each passage that waited below them. While those are joined into parts of at most 64 MiB, a
  collection's codes take at most 64 MiB more, plus 25 bytes for each passage joined, and the codes kept for searches
  on the snapshot just before the newest at most that much again. Every code is read again once a vector is replaced
  or removed, once another file lies at the store's path, or once a search finds counts of the store's vectors
  (changes, vectors written, vectors stored) that adding vectors to the codes held cannot give. A copy put over the
  store in place with the counts held, or those plus vectors added, is taken for the store, so its searches may miss
  passages, until one of those happens or the home process starts again.

## [2.1.0] - 2026-11-28

Faster searches, and searches that run side by side: keyword scoring and the scan of the vectors' codes run in the
compiled extension, a search reads the rows it needs ahead, and the queries of one MCP call run at the same time. The
store layout is that of 2.0, so stores need no upgrade.

### Fixed

- In a terminal that shows colours, `sift worker` printed the colour codes of its hint on where to set
  `SIFT_EMBED_REMOTE` as text (`\x1b[2m…\x1b[0m`) instead of dimming it.
- A store that could not be opened was said to be one that could not be written, with a remedy about read-only
  files. It is now said to be one that cannot be opened, and the remedy names the open file limit.
- Ctrl+C, or a signal to stop, that reached `sift serve` after it wrote the file saying where it listens but before
  it began to answer could end it with exit code 130 or 1, at times leaving that file behind, or leave it hanging. It
  now stops as at any other time.
- A signal to stop `sift serve` that arrived while it was queuing, starting or ending a job could leave it hanging.

### Changed

- Semantic and hybrid search scan the vectors' codes in the compiled extension, on all cores and without copying
  them: over tens of millions of passages, that part of a search takes about half as long.
- Over MCP, the queries of one `search` call run at the same time instead of one after another, each within the
  call's whole budget rather than a share of it, and questions waiting to be embedded reach the model together: a
  call of several queries takes about half as long.
- A search reads the vectors, passages and texts it needs ahead on a few connections of its own at once, then reads
  them in its own transaction: rows not yet in memory are waited for side by side instead of one after another.
  The home process keeps at most 32 such connections open at once; a search that finds none free reads as before.
- Keyword search scores in the compiled extension, without holding Python's interpreter lock: searches running at
  once, such as the queries of one MCP call, no longer wait for each other, and a search spends about half the CPU
  time it did. Hits and their scores are unchanged.
- On Linux and macOS, `sift serve` raises its soft limit of open files to 10,240, or to the hard limit if that is
  lower, so that many searches at once over many collections do not run out of files where the default is low, such
  as 256 on macOS.

## [2.0.0] - 2026-11-28

A rebuild of sift: a new store layout, a keyword index of its own built by a compiled Rust core, and a home process
that serves agents, the browser and the command line. sift 2 does not open the stores of sift 1.x: bring them in
once with `sift import`, as [Updating](https://github.com/tobiaswuerth/sift/blob/main/README.md#updating) describes.

### Added

- `sift import` brings in the collections of a 1.x home with their settings, keeping the vectors of unchanged
  passages.
- `sift serve` is the home process: one per home, on 127.0.0.1, serving MCP, the UI and the CLI with the models
  loaded once. `sift serve --stdio` connects to it, or starts one that exits after 15 idle minutes.
- `sift jobs` lists the home process's background jobs; `--stop` stops one.
- `--offset` and `--budget` on every search, `--candidates` on `query`, and all search options on `mentions`.
- `sift add --agents` and `--no-agents`, `sift status --unreadable`, `sift serve --idle-exit`, `sift ui --no-browser`.
- `--json` and `--color` on every command; `NO_COLOR` and `TERM=dumb` turn colours off.
- [docs/limits.md](https://github.com/tobiaswuerth/sift/blob/main/docs/limits.md) lists every bound sift sets.

### Changed

- Requires Python 3.12 or newer with SQLite 3.38 or newer, as the Python builds of uv, python.org and Homebrew have.
  A Python linked against an older system SQLite, such as Ubuntu 22.04's 3.37, is refused with an explanation.
- Ships a compiled extension, written in Rust, as wheels for Linux on x86-64 and ARM (glibc 2.28 or newer), macOS on
  Apple silicon and Windows on x86-64, for every CPython from 3.12 on. Elsewhere, and on free-threaded builds, pip
  builds it from source, which needs [rustup](https://rustup.rs) (it installs the pinned Rust 1.100.0) and a C
  compiler. Each package includes the licences of the Rust crates built into it.
- Requires PyTorch 2.14 and torchvision 0.29 or newer.
- Each collection is one store, listed in `catalog.sqlite`. Store layouts change through numbered migrations that a
  newer sift applies once; each store records whether older versions may read or write it, and refuses them
  otherwise with a request to upgrade.
- Keyword search uses sift's own index, written in the same transaction as the documents, so it is current as soon as
  `sift index` ends. Terms follow SQLite's `unicode61` tokenizer without diacritics, ranked by BM25. Malformed
  queries, such as one with a word starting with `-` (write `NOT word`), are refused with the position of the error.
- `sift index` builds a new topical order beside the live index and switches to it in one transaction, so keyword
  search keeps answering; an interrupted build resumes on the next run.
- `sift embed` sorts passages by length, writes each batch as soon as it is embedded, and on an NVIDIA GPU compiles
  the model before embedding 20,000 passages or more: 20 to 60 seconds once per process, then about twice the
  throughput. On Windows this uses `triton-windows`. If compiling fails, the model runs uncompiled, and where the
  installed Triton is another release than PyTorch was built for, sift names the one to install.
- The MCP tools are now `search` (hybrid, keyword or semantic; up to 20 queries per call), `get`, `related`,
  `collections` and `reindex`. Agents need a new session to see them.
- MCP `get` takes `documents`, each an id or `{"id": ..., "first_line": ..., "last_line": ...}`, in place of
  `id` and `lines`.
- JSON Lines records and mail attachments are identified as `FILE#KEY`, such as `papers/2024.jsonl#2401.00001`.
- `--json` output is always an object, and errors are too:
  `{"error": {"kind": ..., "code": ..., "message": ..., "remedy": ..., "field": ...}}`. Search results are under
  `hits`, with `collection`, `path`, `first_line` and `last_line` per hit; `sift status` reports `home` and per
  collection `folder`, `agents` and `contents`; `sift links` reports `out` and `into`, and `sift unresolved` reports
  `targets`.
- Exit code 2 means a request was refused as asked, 130 that it was stopped (Ctrl+C), and 1 any other failure.
- Unknown `SIFT_` environment variables are refused by name.
- `sift status` prints a table.
- Renamed options: `sift index --file` (repeatable) replaces `--files`; `sift add --id-field`, `--title-field` and
  `--text-fields` replace `--id`, `--title` and `--text`.
- Folders containing `.obsidian/` are titled by file name unless `--title-from` says otherwise.
- Collection names are limited to 100 characters and may not be a Windows device name (`con`, `nul`, `com1`, …).
- `sift move` works while `sift serve` runs.
- Models other than the defaults must be named at a full commit (`owner/model@<40 hex digits>`) or as a local folder;
  branches, tags and short commits are refused.
- `SIFT_UPDATE_CHECK` is off by default. When on, a command run in a terminal reports a newer version and the
  command that installs it.
- `sift worker` accepts at most 256 texts per request and serves only clients of its own major version.

### Removed

- `sift serve --host` and `--allow-host`, and `sift ui --host`, `--port` and `--allow-host`: the home process serves
  this machine only. `sift worker` still lends a GPU to other machines.
- The keyword syntax `NEAR(...)`, column filters (`meta:`, `title:`) and `^`.
- Self-updating, with `update.lock` and the update logs.
- The Numba dependency.

### Security

- CLI commands authenticate to the home process with a token stored, with its port, in a per-user folder outside the
  home (`%LOCALAPPDATA%\sift` on Windows, `$XDG_STATE_HOME/sift` or `~/.local/state/sift` elsewhere) and readable
  only by the user. MCP and the UI answer only requests addressed to `127.0.0.1` or `localhost`; MCP rejects requests
  from web pages of other sites, and other sites cannot frame, load or trigger the UI
  ([security policy](https://github.com/tobiaswuerth/sift/blob/main/docs/SECURITY.md)).

[Unreleased]: https://github.com/tobiaswuerth/sift/compare/v3.6.3...HEAD
[3.6.3]: https://github.com/tobiaswuerth/sift/compare/v3.6.2...v3.6.3
[3.6.2]: https://github.com/tobiaswuerth/sift/compare/v3.6.1...v3.6.2
[3.6.1]: https://github.com/tobiaswuerth/sift/compare/v3.6.0...v3.6.1
[3.6.0]: https://github.com/tobiaswuerth/sift/compare/v3.5.0...v3.6.0
[3.5.0]: https://github.com/tobiaswuerth/sift/compare/v3.4.0...v3.5.0
[3.4.0]: https://github.com/tobiaswuerth/sift/compare/v3.3.0...v3.4.0
[3.3.0]: https://github.com/tobiaswuerth/sift/compare/v3.2.0...v3.3.0
[3.2.0]: https://github.com/tobiaswuerth/sift/compare/v3.1.1...v3.2.0
[3.1.1]: https://github.com/tobiaswuerth/sift/compare/v3.1.0...v3.1.1
[3.1.0]: https://github.com/tobiaswuerth/sift/compare/v3.0.1...v3.1.0
[3.0.1]: https://github.com/tobiaswuerth/sift/compare/v3.0.0...v3.0.1
[3.0.0]: https://github.com/tobiaswuerth/sift/compare/v2.3.0...v3.0.0
[2.3.0]: https://github.com/tobiaswuerth/sift/compare/v2.2.1...v2.3.0
[2.2.1]: https://github.com/tobiaswuerth/sift/compare/v2.2.0...v2.2.1
[2.2.0]: https://github.com/tobiaswuerth/sift/compare/v2.1.0...v2.2.0
[2.1.0]: https://github.com/tobiaswuerth/sift/compare/v2.0.0...v2.1.0
[2.0.0]: https://github.com/tobiaswuerth/sift/compare/v1.15.2...v2.0.0
