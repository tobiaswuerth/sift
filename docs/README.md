# sift 4: concept

sift indexes documents that live elsewhere and answers retrieval calls by exact words and by meaning together,
citing lines, on hardware its owner controls. It stores derived data only: deleting a store loses time, never
information. It retrieves; the caller, usually a model, reasons and writes.

Written 2026-12-18, after a first engine was built and measured. It replaces the concept of 2026-12-17.

## What it must do

1. **Serve agents:** few tools; answers and instructions that cost few tokens.
2. **Use any hardware fully:** every core and the GPU busy during a sync, from a laptop to several GPUs.
3. **Retrieve fast** from a file format that scales to terabytes of knowledge.
4. **Be one server:** command line and agents land in one engine that starts itself and is reused.
5. **Reach other machines:** models on an agent of another machine, and remote collections.

Nothing else is built unless these need it or a test named in [scope.md](scope.md) admits it.

## Files

| File | Holds |
|---|---|
| [scope.md](scope.md) | Who sift serves and what each needs; what is required, optional and left out |
| [interface.md](interface.md) | The four calls, the query, the answer, tokens, the one server, the settings, the setup |
| [retrieval.md](retrieval.md) | Passages, words, vectors, fusion; what a search costs |
| [storage.md](storage.md) | The store's design, and what it needs to hold terabytes |
| [engine.md](engine.md) | Processes, the pool, sync, the model runtime, hardware, remote agents and collections |
| [documents.md](documents.md) | Office files, PDF, mail and scans: what is read, by which rules, with which model |
| [evidence.md](evidence.md) | Everything measured: models, passage size, runtime, sizes |
| [status.md](status.md) | One table by milestone: done when, what stands, what falls short, what is open |
| [store.md](store.md) | Every file of a home, a store and the agent's folder as built: its owner and when it is deleted |

## Terms

| Term | Meaning |
|---|---|
| home | One folder with the configuration and one store per collection; one engine owns it |
| collection, source | One store, and the folder or remote engine it is derived from |
| document | A file, or one record of a JSON Lines file; its address is `collection/path` or `collection/path#key` |
| field | A named value of a document: front matter, a record's short values; an object's keys are dotted and a list gives one value per item |
| passage | A run of blocks of about 200 words: the indexed unit, one row of a segment |
| span | Adjacent passages of one document: the answered unit, addressed by lines |
| segment, manifest | A batch of documents with the immutable files derived from it; the file that names every live file of one state |
| leg | The search of one representation: words or vectors |
| door | One encoding of the calls: command line, HTTP, MCP |
| agent | The process, one a user and machine, that starts the model workers, decides where each model lies and serves every engine of that user |
| model worker | A process the agent starts to run models on one device: they encode, rank, find a page's regions, read or describe |

## How to read

Each point carries its **standing** and its **state**:

- **Measured:** shown by a measurement of our own in [evidence.md](evidence.md), on sets of up to 25,000 passages
  unless it says otherwise.
- **Cited:** shown by studies or by systems in production, not reproduced here.
- **Required:** a must needs it; the evidence beside it says why.
- **Optional:** suggested; built only once the test named beside it shows a gain.
- State: built, partly, not built.

Sources stand beside the point they support: `[M n]` is section n of [evidence.md](evidence.md); a number such as
`[2405.12497]` is an arXiv paper, `[W...]` an OpenAlex work, `[ACL ...]` an ACL Anthology paper, all found through
sift and read as abstracts; product documentation is linked. `[P]` marks a number proposed until its test has run.
