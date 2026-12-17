# The files of a store

A store is one folder. It holds derived data only: deleting it loses time, never information.

| File | Holds | Written by | Deleted |
|---|---|---|---|
| `MANIFEST-<n>` | One complete state: its segments, their dead-row files, the catalog files, the source and the next file id; ends in a checksum | `sift_store::publish::publish`, linked into place so that an existing number is never replaced | By the sweep after a later manifest is published and no reader holds this one; all but the newest whole one when the store is opened |
| `seg/<id>.text` | The text of each content by its hash, in compressed frames of whole lines, with its blocks and heading titles | `sift_sync` (index stage) through `Collection::place` | By the sweep once no manifest a reader holds names it |
| `seg/<id>.lex` | The rows of the segment (content, lines) and the word index: terms, and for each term its rows by range with their impacts | as above | as above |
| `seg/<id>.vec-<part>` | The vectors of a run of the segment's rows: one sign bit and one 8-bit code per dimension, with the first row, the count and the width | `sift_sync::meaning` (attach) through `Collection::place` | as above |
| `seg/<id>.dead-<v>` | The rows of the segment that no live document refers to, as a bitmap | `sift_sync` (publish) | as above |
| `catalog/<id>` | Documents sorted by path: size, change time, content hash, or why reading failed, or that the document is gone; a later file's row wins | `sift_sync` (publish) | as above |
| `tmp/*` | A file being written, before it is renamed into place | `sift_store::publish::placed` and `publish` | Renamed or removed by its writer; what a crash leaves is removed when the store is opened |
| `LOCK` | Nothing; locked while one process owns the store | `sift_store::lock::Lock` | Never |

Every file but the manifest and `LOCK` is one container: sections in blocks of at most 1 MiB, each with a checksum,
and a footer that lists them, read with two range reads. A published file never changes.

The sweep runs when a store is opened and after each publish. It removes only files under `seg/`, `catalog/` and
`tmp/` and files named `MANIFEST-*`; it spares what a manifest still held by a reader names and what was placed but
not yet published.
