# sift 4

A retrieval engine for documents that live elsewhere. It indexes folders into stores it can rebuild at any time and
answers searches by exact words and by meaning together, citing lines, for agents first and people second.

```sh
sift setup                                # once: where sift keeps its data, GPU or processor; downloads what that needs
sift add notes ~/notes                    # a collection: a folder of Markdown, text or JSON Lines
sift sync                                 # words at once, meaning as it is encoded; reports what changed
sift search "tunnel client vpn* -legacy"  # spans that match, within --size bytes; --also adds a phrasing
sift search tunnel --where 'year >= 2024' # only documents whose fields pass
sift read notes/it/vpn.md:41-67           # exactly those lines; --outline for headings, --find TEXT for lines
sift collections                          # what each collection holds
sift status                               # stages, segments, the model, the doors
sift mcp                                  # the four calls as an MCP server over stdin and stdout
sift serve                                # keep the engine and its model loaded for every client
sift stop                                 # end the engine that sift serve runs for this home
```

**Home.** The settings (`sift.toml`, listed by `sift config`) and one store per collection live in a home folder: `--home`, else
`SIFT4_HOME`, else the folder given to `sift setup`, else `sift4` in the user's data folder (`%LOCALAPPDATA%` on
Windows, `$XDG_DATA_HOME` or `~/.local/share` elsewhere). A folder that holds other files and no `sift.toml` is refused as a home. One engine owns a
home; every other `sift` process (a second agent's `sift mcp`, a CLI call) reaches it through the door it opens on
loopback, or becomes the engine itself when none runs. An engine started this way ends after five minutes without a call
(`SIFT4_IDLE_S` sets other whole seconds) and gives a search that names no deadline 100 ms (`SIFT4_DEADLINE_MS`
sets other whole milliseconds).

**Query.** One string: bare words rank passages by how many of them and how rare they are; `"quoted words"` must occur
in that order; `prefix*` finds words that start so; `-word` or `NOT word` leaves out what holds it; `OR` and `AND` are
read as nothing, as more of the words already rank higher (on the command line, put a query that holds such a word in quotes, and write one that begins with it after the flags and a `--`;
Windows PowerShell 5.1 drops inner double quotes, so write `'\"quoted words\"'` there). Words are compared case-folded
(`Straße` is `strasse`), without accents, compatibility forms (fullwidth letters, ligatures) or invisible marks, and
passages hold at most 4 KiB; a hit shows its passage's whole lines. A phrasing of more than 64 words, as a pasted
paragraph, is searched by words for its first ones and read whole for meaning. Several phrasings in one call are
answered together, each getting its share. Answers lead with their signals: `partial` (what is missing and why) and
`absent` (query words and quoted texts no passage holds, a word with the nearest indexed word).

**Fields.** Front matter of Markdown and the short values of JSON Lines records are a document's fields:
`--where 'year >= 2024 and (tags = ml or tags = nlp) and not draft'` keeps only documents that pass, on both legs.
Tests: `=`, `!=`, `<`, `<=`, `>`, `>=` (numbers as numbers, dates such as `2024-05` at the precision given, other
values as text), a bare field name for presence, `*` in a value for any letters, values with spaces in single or
double quotes; joined by `and`, `or`, `not` and parentheses (at most 32 tests, 16 levels deep). Values are compared case- and accent-blind; a list holds each of its items.
A document holds up to 64 fields, each name and each value up to 200 bytes; a sync reports what it left out. A null in
front matter gives no field.

**Setup.** `sift setup` is the one command that downloads: the model for search by meaning (`voyage-4-nano`, 2.1 GB),
the one that ranks what a search found (`multilingual-reranker-base`, 1.9 GB), ONNX Runtime, which runs them, and for
an NVIDIA GPU the libraries of its route (0.2 GB from NVIDIA). It asks a person at a terminal two things, where sift
keeps its data and whether the GPU or the processor runs the models; an agent answers with
`sift setup --data FOLDER --device gpu`, or takes what fits the machine with `--defaults`. Run again it changes only
what the answers change. What it fetches, from whom and under which licence is listed in
[docs/interface.md](docs/interface.md) 7.

**Meaning.** With a model set, a sync also encodes every passage and a search fuses both legs. The model runs in
`sift-model`, a second binary beside `sift`; `sift model FOLDER --worker TOKEN@HOST:PORT --certificate FILE` uses
one that another machine started with `sift-model --package FOLDER --listen HOST:PORT --token TOKEN --certificate
FILE --key FILE`. The two speak TLS 1.3 and nothing else; without `--certificate` the engine trusts what its
machine's store of certificates vouches for. A model is a package that `sift-model pack` makes from a published
model; it runs through ONNX Runtime, on the GPU with TensorRT or on the CPU. `sift add NAME FOLDER --dimensions 512`
makes a collection keep the first 512 dimensions of each vector, for half the vector storage; a collection keeps
what it was added with. A search's query is answered by the worker before any queued bulk batch. A worker that does
not answer within eleven minutes, or whose link breaks, is ended and started anew at the next call; one that could not
be started is tried again after thirty seconds. A listening worker answers several engines, one call after another.

**Remote collections.** `sift door HOST:PORT` opens a network door for the next `sift serve`, answered with the
named tokens that `sift token add NAME --collection COLLECTION` gives out (each listing tokens without their text;
`sift token withdraw NAME` refuses one at its next call, and a collection that is removed leaves every token's
reach); another home adds a collection of it with `sift add papers --remote HOST:PORT --token TOKEN --as notes`, and
searches and reads it with its own collections; answers from several engines are merged by turns. A door that other
machines reach shows a certificate (`sift door HOST:PORT --certificate FILE --key FILE`) and speaks TLS 1.3, as a
model worker does.

Formats today: Markdown (`.md`, `.markdown`), text (`.txt`, `.text`) and JSON Lines (`.jsonl`, `.ndjson`, one
document a record).

Development: `cargo xtask gate` (see [AGENTS.md](AGENTS.md)). The files of a home and a store:
[docs/store.md](docs/store.md).
