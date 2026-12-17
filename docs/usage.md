# Using sift

Details beyond the [README](https://github.com/tobiaswuerth/sift#readme).

- [Collections](#collections): adding, indexing, leaving files out, where sift keeps its files
- [Searching](#searching): modes and scores, options, keyword syntax, reading documents
- [Front matter and filters](#front-matter-and-filters)
- [What sift reads](#what-sift-reads): formats, JSON Lines, documents and scans, emails
- [Linked notes](#linked-notes)
- [Output and errors](#output-and-errors): UTF-8, JSON, problem codes, exit codes
- [The home process](#the-home-process): `sift serve`, agents, jobs
- [The browser UI](#the-browser-ui)
- [Measuring search on your own documents](#measuring-search-on-your-own-documents)

## Collections

A collection is a folder sift indexes: `sift add FOLDER [--name NAME]` adds it, `sift index` reads its files into the
collection's store and `sift embed` embeds their passages. Both are incremental: they process only new and changed
files, remove deleted ones, and an interrupted `sift embed` continues where it stopped. Files that can't be read at
the moment (access denied, a network share that doesn't answer), and those of a collection whose folder is missing,
keep what was stored.

A folder inside a collection, or holding one, isn't added, as its files would be indexed twice; `--nested` adds it
anyway. Running `sift add` on a folder that is already a collection changes that collection's settings:
`--title-from`, `--follow-links` and `--agents`.

**Active and inactive.** `sift deactivate NAME ...` leaves collections out of searches, and of `sift index` and
`sift embed` unless named. Their stores stay, `reindex` still updates them, and `sift activate NAME ...` takes them
back. `sift add FOLDER --no-agents` hides a collection from agents only: the MCP tools neither list nor search it,
while your own commands and the UI do.

**Status.** `sift status` shows a table of the collections: folder, documents, passages, how many are embedded and by
which model, the size of each store, and the links of collections holding any. A store that can't be read (a drive not
connected, damaged, or written by a newer sift) is reported beside it, `sift status` then ends with exit code 1, and
searches pass it over; sift never recreates such a store. `--unreadable` lists the files that could not be read, and
why. With `--json` each collection gives `name`, `folder`, `store`, `active`, `agents` and its `contents`, whose `state`
is `counted`, with `documents`, `chunks`, `embedded`, `model`, `stored_bytes`, `links`, `unresolved`, `fields`,
`unreadable` and `unreadable_files`, or `unavailable`, with the reason.

**Files gone.** `sift index` drops the documents of files that are gone. But a folder that is missing, or holds none of
its files any more, keeps what is stored, and `sift index` says so: a drive that isn't mounted, or a folder being
refilled, is not treated as emptied. `sift index` skips the collection of a missing folder (exit code 1) and keeps an
emptied one as indexed. If its files are gone for good, `sift rm NAME` forgets the collection.

### Leaving files out

sift reads the files it has a reader for, except in folders whose name starts with a dot (`.obsidian/`, `.git/`), in
`node_modules` and `__pycache__`, in folders Windows marks both hidden and system, and in linked folders (symbolic
links, junctions). A linked file is read as the file it points to if that lies in the collection's folder too; one that
links to outside it is left out, and reported, as a link may lead to any file of the machine: `sift add FOLDER
--follow-links` reads those too, for a collection added before as well, and `--no-follow-links` leaves them out again;
the next `sift index` follows either. A `.siftignore` in the collection's folder leaves out more, in gitignore's
syntax:

```gitignore
drafts/
/exports
*.tmp.md
**/private/**
!private/README.md
```

- `*`, `?` and `[abc]` match within a name, `**` across folders. A pattern with a slash at its start or middle is
  taken from the collection's folder; one without matches at any level; a trailing slash matches folders only.
- `!` takes back what an earlier pattern left out, but never a file in a folder left out.
- Folders are separated by `/`, on Windows too; `\` escapes the next character (`\#notes.md`).
- Patterns are case-sensitive where the file system is: on Windows and macOS they ignore case.

Only the `.siftignore` in the collection's folder counts. If it can't be read, `sift index` skips the collection and
says so. The next `sift index` applies a changed `.siftignore`, reading files it no longer leaves out and dropping those
it now does; `reindex` refuses files it leaves out, and so does the UI's Open the file, which also refuses every file
of the collection while its `.siftignore` can't be read.

### Where sift keeps its files

Everything sift keeps lies under `SIFT_HOME` (`~/.sift`), except stores placed elsewhere, the home process's file in
your own folder (below) and the models in Hugging Face's cache:

| Path | What | Lifecycle |
|---|---|---|
| `catalog.sqlite`, `catalog.sqlite-wal`, `catalog.sqlite-shm` | The catalog: the collections, their folders, choices and stores, and the home it was last written in | Made by the first `sift add`; the `-wal` and `-shm` files are SQLite's, beside it while a sift has it open and left by one that only read it |
| `collections/NAME.sqlite`, `NAME.sqlite-wal`, `NAME.sqlite-shm` | A collection's store: documents, passages, the keyword index, links, vectors | Made by `sift add`, moved by `sift move`, deleted by `sift rm` (one open elsewhere or in a folder that is gone then, by the next `sift index` once the program has stopped or the folder is back) |
| `collections/NAME.sqlite.writer`, `NAME.sqlite.writer-journal` | Locked while a command writes the store, so one writes at a time | Made by the first write; moved and deleted with the store |
| `NAME.sqlite.part`, `NAME.sqlite.part-journal` | A store being copied to another drive by `sift move`, at its new place | Renamed to the store once copied; deleted if the copy stops |
| `server.writer`, `server.writer-journal` | Locked while `sift serve` serves this home, so one home process serves it | Made by the first `sift serve`; delete freely while none runs |
| `worker/token`, `worker/cert.pem`, `worker/key.pem` | `sift worker`'s access token, certificate and private key, readable by you only | Made on its first start, each through `FILE.PID.part` for a moment; delete the folder to make a new key |
| `sharing/token`, `sharing/cert.pem`, `sharing/key.pem` | The access token, certificate and private key with which `sift serve --host` answers other machines, readable by you only | Made the first time it answers them, each through `FILE.PID.part` for a moment; delete the folder to make a new key, which the machines that connect need again |
| `worker.writer`, `worker.writer-journal` | Locked while `sift worker` runs | Made by the first `sift worker`; delete freely while none runs |
| `logs/COMMAND-DATE.log` | What `add`, `rm`, `move`, `activate`, `deactivate`, `index`, `embed`, `serve`, `worker` and `import` said, timed, with errors; the home process's requests by name and time, without their queries; `sift serve --stdio` writes its own, `stdio-DATE.log` | The latest 20 of each command kept; past 16 MB a log goes on in a new part, its last 3 kept as `.log.1` (the latest) to `.log.3`; delete freely |
| `update.json` | With `SIFT_UPDATE_CHECK=on`: when PyPI was asked, the latest version it named, or why asking failed | Rewritten at most daily, through `update.json.RANDOM` for a moment; delete freely |

A home can be moved or copied as a whole, to another folder or drive, with `SIFT_HOME` then pointing there: the stores
under its `collections/`, and the folders of collections that lie inside it, go with it, and every command finds them
where they now lie. A copy is a home of its own: `sift index`, `sift move` and `sift rm` in it change its stores and
leave the original's as they were. Stores and folders elsewhere stay where they are, and a copy shares them with the
original: what `sift index` writes to such a store both see, and a `sift move` or `sift rm` in either takes it from the
other.

This holds once this version of sift has opened the home where it lies: a home of sift 2.2.0 or older records no place,
and the first command of this sift takes the place it finds the home in as the home's own. Run any command, such as
`sift status`, on a home before moving or copying it; a home moved before that is moved back, used once, and moved
again, and a copy made before that is deleted and made anew.

The home process keeps one file outside the home, in your own folder (`%LOCALAPPDATA%\sift` on Windows,
`$XDG_STATE_HOME/sift` or `~/.local/state/sift` elsewhere), so that only you may read it wherever the home lies:

| Path | What | Lifecycle |
|---|---|---|
| `servers/KEY.json` | The port, process, token and version of the home process that serves a home (KEY from the home's path), and the models, OCR and GPUs it uses, readable by you only | Written by `sift serve` through `KEY.json.PID.part` for a moment, deleted when it stops; one a killed `sift serve` left is replaced by the next |

`sift import` ([Updating](https://github.com/tobiaswuerth/sift#updating)) writes a store beside each one it brings
in, and nothing else there:

| Path | What | Lifecycle |
|---|---|---|
| `NAME-v2.sqlite` and its files as above | The collection's store, beside the `NAME.sqlite` it was brought in from | Made by `sift import`; then a store like any other |

A store can lie anywhere else:

```bash
sift add ~/archive --store /mnt/big/sift            # a new collection's store in another folder
sift add ~/archive --store /mnt/big/archive.sqlite  # or under a name of your choice
sift move /mnt/big/sift                             # every collection's store into another folder
sift move archive /mnt/big/archive.sqlite           # one collection's
```

A move on the same drive is instant; to another drive the store is copied, then deleted. Through `sift serve` a move
waits for the searches that read the store, and the next searches wait for it; without it, a move refuses while another
sift has the store open, saying so. A move refuses a place where a file lies already: a store, or the log, shared
memory or journal SQLite keeps beside one (`NAME.sqlite-wal`, `-shm`, `-journal`), which SQLite would read into the
moved store.

## Searching

| Search | Command | MCP tool | Finds | Score |
|---|---|---|---|---|
| Keyword | `sift search` | `search`, mode `keyword` | Exact keyword matches, ranked by BM25 | 0 and up |
| Semantic | `sift vsearch` | `search`, mode `semantic` | Passages close in meaning | cosine, -1 to 1 |
| Hybrid | `sift query` | `search`, mode `hybrid` (the default) | Keyword and semantic candidates reranked by a cross-encoder: the best for RAG | the reranker's, moved by the cosine |
| Similar | `sift similar` | `related` | Documents like a given one, by its id | cosine, -1 to 1 |

Scores compare only the results of one search. Each result is a document with its best passage; a paper that several
collections hold under one DOI (front-matter `doi`) is one result, the best ranked copy, listing the others under
`also`.

### Options

The commands' options; the MCP tool `search` takes the same as parameters (`k`, `collections`, `path`, `filters`, ...).

| Option | Effect |
|---|---|
| `-k N` | Number of results, at most 10,000 |
| `-c NAME`, `--collection NAME` | Only this collection; repeated, each of them |
| `--path GLOB` | Only paths within the collection that match, e.g. `"2024/*"` |
| `-f KEY=VALUE`, `--filter KEY=VALUE` | Front-matter filter, repeatable ([below](#front-matter-and-filters)) |
| `--fields url,created` | Front-matter fields to show with each hit, or `*` for all |
| `--compact` | Results without their text |
| `--all-passages` | Every passage found, several per document, and copies of one work apart |
| `--sort=-created` | Order the `k` results by a front-matter field instead of score; `-` for descending; values that are no number or date come after those that are, either way. It orders the best `k`, not every match: for the newest of all, filter on a range too (`-f created>=2026`) |
| `--links-to`, `--linked-from` | Only documents linking to a note, or linked from it ([Linked notes](#linked-notes)) |
| `--adaptive` | Only the results before the largest drop in score, and five more, up to `k` |
| `--offset N` | Leave out the first N results, to page through them: `--offset 10 -k 10` gives results 11 to 20 (in hybrid search, see `--candidates`) |
| `--budget SECONDS` | Stop after about this long, once anything is found, with the results marked `partial` |
| `--candidates N` | Hybrid search only: how many passages each of keyword and semantic search hands the reranker (default 40). A page whose offset plus `k` reaches it takes more, reranked anew, so it may repeat or skip hits of the pages before, and says so (`ranked_anew` in JSON): to page deep, set it above the deepest offset plus `k`, and more where copies of one work collapse into one hit |

Over MCP, `search` takes up to 20 queries in one call and searches them at the same time, each within the budget,
returning the results of each.

### Keyword syntax

`search` requires every word; when no passage holds them all and the query has no operators, it returns passages with
any of them, ranked by BM25, and says it loosened the query. Write words, `"phrases"`, `prefix*` (one word of letters
and digits), `AND`, `OR`, `NOT` and parentheses: `'"notice period" AND (contract OR agreement)'`. Operators are
capitals. Words side by side bind closest, then `NOT`, then `AND`, then `OR`: `a NOT b c` leaves out what holds both
b and c, and `a NOT (b OR c)` what holds either. A quote inside a phrase is written `""`. A word under `NOT` only
leaves passages out and adds nothing to a score.

A query sift can't read is refused, saying where: a quote or a parenthesis not closed, a `)` that closes nothing,
`NEAR(...)`, which sift doesn't support, or a word that starts with `-`: write `contract NOT java` to leave out what
holds java, or `"-5"` in quotes to search for it. Any space separates words, including a no-break space and the
ideographic space of East Asian text.

The front matter is searched too, so an author's name or an id finds its documents.

### Reading a document

```bash
sift get handbook/hr/leave.md                           # the whole document
sift get handbook/hr/leave.md --lines 14-23             # only some lines, e.g. a hit's
sift get handbook/hr/leave.md --fields owner,modified   # front-matter fields, then the text
sift get handbook/hr/leave.md handbook/hr/travel.md     # several, each headed by its id
```

An id is `collection/path`, or the file's absolute path. After the collection, the end of a path is enough when only one
document's path ends with it (`handbook/leave.md`); where several do, sift names them. Over MCP, `get` takes documents
as ids or as `{"id": ..., "first_line": 14, "last_line": 23}`. An MCP answer holds at most 100,000 characters of text: a
longer text is cut at a line, and the answer says which lines are left out and how to get them.

## Front matter and filters

YAML front matter of flat `key: value` lines becomes filterable metadata. Lists can be in brackets (`aliases: [Hans
Mueller, H. Müller]`, over several lines too) or one `- item` per line. A value is read as JSON first, so a program can
write each value as JSON and get exactly that value back; anything else is read as YAML-like text. Text over several
lines goes on the indented lines below `key: |`, which keeps its lines, or `key: >`, which joins each paragraph's.

```markdown
---
title: "Travel expenses"
departments: ["finance", "hr"]
year: 2025
---
```

```bash
sift query "per diem abroad" -f departments=finance -f year=2025
sift search policy -f departments=finance -f departments=legal   # either department
sift search policy -f departments!=legal                         # not legal
sift search invoice -f "created>=2024-06" -f "created<2025"      # a range
```

- Filters on different fields must all hold. Repeated on one field, `=` matches any of the values and `!=` excludes
  all of them; documents without the field stay in.
- A list field matches when it contains the value.
- A value matches whether the document writes it as a number or as text: `-f year=2024` finds `year: 2024` and
  `"year": "2024"`, and `true` and `false` likewise.
- Ranges take `>`, `>=`, `<`, `<=`. Dates compare at the precision given: `created<=2024` includes all of 2024, and a
  date passes over values that don't start with a year (`created: draft`); a number compares with the number a date
  starts with, and passes over text that doesn't start with one (`year: unknown`).
- Field names are as written in the front matter: `-f journal-ref=Nature`, `-f "date created>=2024"`.
- A filter that needs a field, `=` or a range on it, rules out a collection none of whose documents holds that
  field without searching it, and the search names the fields its documents hold.
- Over MCP, `filters` takes the same, as a list of `{"field": ..., "operator": ..., "values": [...]}`.

A document's title is its `title` field, else its first heading outside code, else its file name (with
`--title-from name`, the file name first; the default in an Obsidian vault, a folder holding `.obsidian/`). A note of
front matter alone, or with a line that no field takes, has its front matter as a passage. Lines between two `---`
lines are front matter only if each could be part of it (`key: value`, `- item`, indented, a closing bracket, a
comment or blank); a paragraph between two thematic breaks stays text, and is searched.

## What sift reads

| Format | Read as |
|---|---|
| Markdown, text (`.md`, `.markdown`, `.txt`) | Passages of at most 3,000 characters on line boundaries, preferring headings, each overlapping the one before by up to 300; YAML front matter as metadata |
| JSON Lines (`.jsonl`, `.ndjson`) | One document per line ([below](#json-lines)) |
| PDF, Word, PowerPoint, Excel, OpenDocument, RTF, EPUB, HTML | Markdown, by [Xberg](https://github.com/xberg-io/xberg) |
| Scanned PDFs | Markdown, by OCR ([below](#documents-and-scans)) |
| Saved emails (`.eml`) | The message, and each attachment as a document of its own ([below](#emails)) |

Text files are read as UTF-8, or UTF-16/UTF-32 after a byte order mark; text that isn't valid UTF-8 is read as
Windows-1252, which Notepad and Excel used to save, so that "Müller" stays "Müller". A web page (`.html`, `.htm`) is
read as a text file when it starts with a byte order mark or its letters beyond ASCII are valid UTF-8, whatever its meta
says; else in the encoding its `<meta charset>` or `<meta http-equiv="Content-Type">` names in its first 1,024 bytes, as
browsers read it; else as any text file. Damaged files are skipped and reported until they change. A file whose reader
crashes, or doesn't finish in time (ten minutes, longer for a large file) and then not in one more try (two minutes,
longer for a large file), is skipped and reported once, and read again only once it changes, or by the next version of
sift. Old binary Office files (`.doc`, `.ppt`, `.xls`) aren't read.

A JSON Lines record or an email attachment is a document named after its file and a `#`: record `T-1042` of
`2025/tickets.jsonl` is `2025/tickets.jsonl#T-1042`, attachment `contract.pdf` of `offer.eml` is
`offer.eml#contract.pdf`.

### JSON Lines

Each line is a JSON object; sift finds its parts by field name:

| Part | Field |
|---|---|
| id | `id` or `_id`, a text or a whole number, else the line number; an empty or blank one counts as none |
| title | `title`, `name`, `headline` or `subject` |
| text | the first of `text`, `content`, `body`, `abstract`, `description`, `summary`, else the longest string; a list of strings becomes paragraphs |
| metadata | every other field, as front matter |

Line `{"id": "T-1042", ...}` of `2025/tickets.jsonl` in collection `support` is `support/2025/tickets.jsonl#T-1042`.
Records without an id are keyed by line number, so a line inserted above them embeds every record after it again; give
every record an id or none. Other field names, when the collection is added:
`sift add ~/qa --id-field key --title-field question --text-fields question,answer`. Once an id field is named, a
record without it is skipped. Lines that aren't objects, have no text or repeat an id are skipped and reported.

### Documents and scans

Office documents, PDFs, e-books and web pages become Markdown: headings stay headings, slides become sections, sheets
tables, and `get` returns that Markdown. Their properties become metadata where present: `title`, `authors`,
`subject`, `keywords`, `language`, `created`, `modified`. A web page's title is its first heading, else its file name.

**Scans** (PDFs without text, as scanners and phones make them) are read by
[LightOnOCR-3](https://huggingface.co/lightonai/LightOnOCR-3-1B) (1B parameters, Apache-2.0), page by page as Markdown,
tables and columns in reading order; a table whose cells span rows or columns stays HTML. Their metadata says `ocr`.

- At most the first 500 pages of a scan, 32 at a time. The first scan downloads the model.
- On a GPU if there is one, up to 8 pages at once (about 75 dense pages a minute on a 24 GB GPU), else on the CPU, 2
  at once, which takes minutes a page and at most the first 50 pages: `sift index` says so once, and
  `SIFT_OCR=off` skips scans. With `SIFT_WORKER` set, the [worker](worker.md) reads them, on its GPU or else its CPU,
  and nothing is read on this machine.
- A scan skipped because the GPU's memory was taken, or OCR failed or its worker could not be reached, is read again
  by the next `sift index`; so are those skipped while `SIFT_OCR` was `off`, once it is `on`, and those sift 2 left
  unread for want of a GPU.
- `reindex` reads a scan as `sift index` does, in a job of the home process, so searches go on meanwhile.

### Emails

A `.eml` is a document titled by its subject, with `From`, `To`, `Cc` and `Date` above its plain text (else its HTML as
Markdown). Its metadata: `from`, `to`, `cc` (bare addresses), `date` (ISO 8601, in UTC where the mail gives its time
zone), `message_id`, `in_reply_to`, `attachments`.

Each attachment sift can read is a document of the mail: `mail/2026/offer.eml` holds
`mail/2026/offer.eml#contract.pdf`. A forwarded mail is one too, named by its subject if it has no file name, with its
attachments below it. An attached text file that isn't valid UTF-8 is read in the charset its part of the mail names,
where Python knows that name. An attached web page that isn't valid UTF-8 is read in that charset where browsers know
its name, such as `x-cp1251` but not `cp850`; a web page's byte order mark comes first. A part that names UTF-8 or
US-ASCII, as many mailers name every part, says nothing of its bytes: they are read as they would be in a file, a web
page by its meta. A web page of ASCII bytes alone, such as one in ISO-2022-JP, is read in its part's charset too. An
attached text file or web page of ASCII bytes alone is read in UTF-16 where its part names UTF-16 and the bytes hold a
NUL, as UTF-16 without a byte order mark does and ASCII text doesn't. The text or HTML of the mail itself is read in
the charset its part names where Python knows that name, else as a text file: only attached web pages go by their meta
and by names only browsers know.

```bash
sift search "price list" -f from=anna@acme.example -f "date>=2026-06"
```

## Linked notes

In an Obsidian vault, or any folder of Markdown notes that link to each other, sift keeps each note's links as written
and resolves them when asked, as Obsidian does. Obsidian names notes by file name, so a vault is titled by file name
(`--title-from name`, the default for a folder holding `.obsidian/`; for a vault added before, the same command
retitles).

**Links** are `[[Note]]`, `[[Folder/Note]]`, `[[Note|text]]`, `[[Note#Heading]]`, `[[Note#^block]]`, embeds
(`![[contract.pdf]]`) and Markdown links (`[text](../People/Hans.md)`), in the text and, as wikilinks, in front-matter
values (`org: "[[Acme AG]]"`). Links in code, to web addresses and to files sift doesn't read are left out.

**A link resolves** within its note's collection, in this order: a relative path, from the note's folder; a path, to
the file with that path, else the one file whose path ends with it; a name, to the one file of that name, or of several
the one in the note's folder; else the one note whose `aliases` hold it. Names compare in any case, without `.md`. A
link several files match is ambiguous; one none matches is unresolved, a note not written yet. Resolved when asked,
links follow notes as they come and go.

```bash
sift links vault/People/Hans.md                  # the note's links, and where each leads
sift links "Hans Müller" --direction in          # the notes linking to it, with the lines
sift links "Acme AG" --direction in --field org --depth 2   # through org only, two steps
sift unresolved -c vault                         # notes the vault lacks, most linked first
sift mentions "Hans Müller" --also emails        # documents naming the note without a link
sift search contract --links-to "Acme AG"        # only documents linking to Acme AG
sift search contract -f "org=[[Acme AG]]"        # org links to Acme AG, however written
```

A note is named by its id, or as links name it if one note answers to that. `mentions` looks for a note's file name,
title and aliases, and the values of the fields `--also` names, as phrases (ä, ö, ü, ß also as ae, oe, ue, ss; names
under three characters left out). `links` returns at most 50 links each way and `unresolved` at most 50 targets; `-k`
sets another limit, up to 10,000.

**A note just written** is found by the next search once the agent calls `reindex`: it reads those files at once, or
drops the documents of files that are gone, and, where the collection is embedded, embeds every passage of it that
lacks a vector. From the command line, `sift index --file` does the same, and `sift embed` embeds.

## Output and errors

Results go to standard output, and what sift says while it works (progress, notes, errors and what to do) to standard
error. sift writes UTF-8, whatever the console's code page; in Windows PowerShell 5.1,
`[Console]::OutputEncoding = [Text.UTF8Encoding]::new()` lets a script read it as written. Colours follow `--color`
(`auto`: in a terminal), and `NO_COLOR` or `TERM=dumb` turn them off.

With `--json` the answer is one JSON object on standard output. A refusal or a failure is one too,
`{"error": {"kind": ..., "code": ..., "message": ..., "remedy": ..., "field": ...}}`, and standard error says it as
without `--json`. Documents or collections a command could not read are listed in its answer with the same `code`,
`message` and `remedy`. A `code` is one of `invalid_request`, `ambiguous`, `taken`, `too_many_words`,
`widened_enough`, `field_not_held`, `not_found`, `folder_missing`, `unknown_collection`, `unknown_document`,
`unknown_note`, `inactive_collection`, `store_unavailable`, `store_missing`, `store_damaged`, `catalog_damaged`,
`store_newer`, `sqlite_too_old`, `keywords_remade`, `not_embedded`, `other_model`, `out_of_time`, `busy`,
`model_unavailable`, `machine_unavailable`, `unauthorized`, `os`, `stopped` and `internal`. A failure sift did not
foresee is `internal`: its traceback goes to standard error, and with `--json` the error is on standard output all the
same.

| Exit code | Means |
|---|---|
| 0 | Done |
| 1 | Failed: a document not found, a store that can't be read, a collection skipped |
| 2 | Refused as asked: a flag or value sift doesn't take, a query it can't read |
| 130 | Stopped, as by Ctrl+C |

## The home process

`sift serve` is the home process: one process per home for you, your agents and your browser. It answers MCP
(streamable HTTP) at `http://127.0.0.1:8765/mcp`, the UI under `/ui`, and your own `sift` commands, which find it by
`servers/KEY.json` ([above](#where-sift-keeps-its-files)) and send it what they are asked. It keeps the models and the
vectors' codes loaded, runs searches side by side, and frees the GPU after 5 minutes without use. Without it, each
command loads what it needs itself.

| Option | Effect |
|---|---|
| `--port N` | Another port than 8765 on 127.0.0.1; `0` for any free one |
| `--stdio` | MCP over standard input and output, for an agent that starts its servers itself: it talks to the home process, starting one if none runs (on Windows in a minimized window), which leaves after 15 minutes without a request |
| `--idle-exit SECONDS` | Stop after this long with no request and no job |
| `--plain` | Print log lines alone, without the live panel |

In a terminal that takes escape sequences, a live panel at its bottom shows what the home process does, redrawn in
place about 4 times a second while what it says scrolls above it:

```
 queries  ●●●◐◐◆○  412 answered · 3 failed in the last hour
machines  laptop ● 3 ms
          desk ✗ 3 pings missed: timed out · last answered 2 m 5 s ago
  worker  gpu-box ● 2 ms
    jobs  #3 index notes · running for 12 s
```

- **queries**: a dot for each search (of every kind, from you, your agents, the UI or other machines) and `get` in
  flight: `●` searching here, `◐` waiting on another machine, `◆` embedding or reranking (here or on the worker), `○`
  queued, `✗` failed (for 5 seconds); counts take the place of dots that do not fit. Then those answered and failed
  in the last hour.
- **machines** and **worker**: each connected machine and the `SIFT_WORKER` by their pings
  ([sharing](sharing.md#what-it-does)): the round trip of the last answered, or the pings missed and why.
- **jobs**: what runs or waits in the background, as `sift jobs` lists it.

Redirected to a file or run as a service, it prints its log lines as before. `sift top` draws the same panel for a home
process that runs elsewhere, such as one an agent started, and below it the panel of its worker, until Ctrl+C;
redirected, it prints them once, and `--json` prints the home's board.

- It listens only on 127.0.0.1 and answers only requests addressed to `127.0.0.1` or `localhost`. Your commands send it
  the token it keeps in your own folder; MCP and the UI refuse pages of other sites. What this protects against, and
  what it does not: [security](SECURITY.md).
- It serves the user who started it. It says so when its settings (the models, OCR, GPUs, a worker) differ from the
  command's; stop it to use yours.
- A home process of an older sift whose answers this one cannot read, as one an agent started before an upgrade, is
  refused by the commands, `sift ui`, `sift serve` and `sift serve --stdio` alike: they name its port and process and
  the command that stops it (`taskkill -PID N -F` on Windows, in cmd, PowerShell or Git Bash alike; `kill N`
  elsewhere). Once it is gone, `sift serve --stdio` starts one of this sift for the next message it gets. One started
  for an agent leaves by itself after 15 idle minutes, but not while agent sessions from before the upgrade still call
  it; and a client whose session began while it was refused may take sift for a failed server and ask nothing more.
  So after upgrading, stop it with the command named and restart or reconnect the agents that use sift.
- A home process whose sift was updated or removed since it started goes on answering with the code it started with.
  It says so with every command it answers, and in the instructions of every agent that connects, with its port and
  process and the command that stops it; it does not stop itself. It tells by the metadata file of the sift it runs,
  which an update replaces, so a home process of sift 2.2 or earlier says nothing.
- Writes wait for the searches reading a store, and searches wait for a removal or a move; each store takes one write
  at a time.
- On Linux and macOS it raises its soft limit of open files to 10,240, or to the hard limit if that is lower. An error
  that a store cannot be opened and names the open file limit means the hard limit is too low for the searches it
  runs: raise it (`ulimit -Hn`, or `LimitNOFILE=` for a systemd service).
- It keeps at most 384 connections open and closes those past them as they come, so that idle connections cannot end
  it; a request without a whole head within 5 seconds is closed too.
- An agent's `reindex` runs as a job: `sift jobs` lists the jobs that run or wait, and `sift jobs --stop 3` stops one at
  its next step, keeping what it wrote; a job still waiting ends at once, before it writes anything.
- What it says is kept in `SIFT_HOME/logs`, its requests by name and time, without their queries.
- To lend a GPU to other machines, without the stores: [worker](worker.md).

## The browser UI

`sift ui` opens the UI of the home process in your browser, at `http://127.0.0.1:8765/ui` for the default port; if no
`sift serve` runs, it serves the home itself on a free port until you stop it. `--no-browser` prints the address without
opening the browser.

![sift ui in dark mode: a keyword search over the ACL Anthology, filtered by venue, with the publishers, months and places of the papers found to drill into](https://raw.githubusercontent.com/tobiaswuerth/sift/main/docs/images/ui-browse-dark.png)

- **Search** by keywords, meaning or both; found words are marked.
- **Drill down** through collections, folders and the results' front-matter values with their counts; each a click to
  filter by. Sort by any front-matter field.
- **Read** a result beside the list, its passage marked, with its front matter as filters, its similar documents,
  backlinks and links, and the original file (PDFs in the browser's viewer; other files open without running their
  scripts).
- Every view has its own address, and the pages run no scripts.

## Measuring search on your own documents

`sift bench` runs each search mode over questions whose answers you know and reports nDCG@10, MRR@10, Recall@10 and the
time per query. Write the questions as an agent would ask them, with the ids of the documents that answer them; the
keyword mode searches their words, and sift reports what a mode could not search:

```json
[
  {"query": "Which supplier terms changed in 2025?", "relevant": ["work/contracts/supplier-2025.docx"]},
  {"query": "onboarding checklist for new hires", "relevant": {"work/hr/onboarding.pdf": 2, "work/hr/it-setup.md": 1}}
]
```

```bash
sift bench questions.json            # -c NAME: one collection only
```

A few dozen questions are enough to compare modes, or to see whether a change helps your documents. Grades are
optional, from 0 to 10: 2 for the answer, 1 for a useful one, 0 for one read and found irrelevant. A copy of the same
paper listed under `also` counts as found.
