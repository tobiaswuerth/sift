# The files of a home and its stores

A home is one folder:

| File | Holds | Written by | Deleted |
|---|---|---|---|
| `sift.json` | The configuration: the collections (a folder, or a remote engine's address, token and collection), the model, the network door's address and token | `sift add`, `remove`, `model`, `door` through `Home::write` (a draft renamed over it) | Never by sift |
| `sift.json.lock` | Nothing; locked while a command reads, changes and writes `sift.json`, so that two at once lose no change | `Home::changing` | Never |
| `door.json` | The loopback address and token of the engine that owns the home | `sift_serve::host::Host` when it opens | By that host when it closes, if it still names it |
| `stores/<name>/` | The store of a collection, as below | The engine | By `sift remove` when no engine runs, else when the engine starts next; on start, every store no collection names |
| `LOCK` | Nothing; locked while one engine owns the home | `sift_store::lock::Lock` | Never |

Files written on Unix are readable by their owner only (the stores hold derived copies of private documents, the
configuration and the door their tokens).

A store is one folder. It holds derived data only: deleting it loses time, never information.

| File | Holds | Written by | Deleted |
|---|---|---|---|
| `MANIFEST-<n>` | One complete state: its segments, their dead-row files, the catalog files, the source, the next file id and the version of the rules its rows were derived by (word rules and where passages lie); ends in a checksum. A store whose newest manifest names other rules is opened as an empty state, published over it, and the next sync derives every document again | `sift_store::publish::publish`, linked into place so that an existing number is never replaced | By the sweep after a later manifest is published and no reader holds this one; all but the newest whole one when the store is opened |
| `seg/<id>.text` | The text of each content by its hash, in compressed frames of whole lines, with its blocks and heading titles | `sift_sync` (index stage) through `Collection::place`; `sift_sync::merge` when segments are merged | By the sweep once no manifest a reader holds names it |
| `seg/<id>.lex` | The rows of the segment (content, lines) and the word index: terms, and for each term its rows by range with their impacts; a document's fields are terms that start with the byte 0x01, `key=value` | as above | as above |
| `seg/<id>.vec-<part>` | The vectors of a run of the segment's rows: one sign bit and one 8-bit code per dimension, with the first row, the count and the width | `sift_sync::meaning` (attach) through `Collection::place`; `sift_sync::merge` | as above |
| `seg/<id>.dead-<v>` | The rows of the segment that no live document refers to, as a bitmap | `sift_sync` (publish) | as above |
| `catalog/<id>` | Documents sorted by path in blocks of 128, with the first path of each block, a Bloom filter of the paths (10 bits a path) so that a lookup reads only files that may hold the path, and their content hashes sorted with each row's number: size, change time, content hash, or why reading failed, or that the document is gone; a later file's row wins | `sift_sync` (publish), which also folds the newest four files of one size tier into one | as above |
| `tmp/*` | A file being written, before it is renamed into place | `sift_store::publish::placed` and `publish` | Renamed or removed by its writer; what a crash leaves is removed when the store is opened |
| `LOCK` | Nothing; locked while one process owns the store | `sift_store::lock::Lock` | Never |

Every file but the manifest and `LOCK` is one container: sections in blocks of at most 1 MiB, each with a checksum,
and a footer that lists them, read with two range reads. A published file never changes.

The sweep runs when a store is opened and after each publish. It removes only files under `seg/`, `catalog/` and
`tmp/` and files named `MANIFEST-*`; it spares what a manifest still held by a reader names and what was placed but
not yet published.

After each sync the segments are merged: eight of one size tier (by live rows, tiers a factor of eight apart; a
segment of a million live rows or more is final, as a merge builds its files in memory) become one, and a segment
whose dead rows pass a fifth of it is written again without them. Only segments whose rows are all encoded, or none,
take part, so a merge never loses or recomputes vectors.
