# sift 4

A retrieval engine for documents that live elsewhere: it indexes a folder into a store it can rebuild at any time and
answers searches by exact words, citing lines. This repository holds the engine's core; the encoder path (search by
meaning) is not built yet.

```sh
sift --store STORE sync FOLDER        # bring the store in line with the folder; reports each stage
sift --store STORE search "words -not"  # spans that match, within --size characters
sift --store STORE read PATH:3-9      # exactly those lines
sift --store STORE status
```

What it reads today: Markdown (`.md`, `.markdown`), text (`.txt`, `.text`) and JSON Lines (`.jsonl`, `.ndjson`, one
document a record). Quoted phrases and prefixes are refused until the index keeps word positions.

Development: `cargo xtask gate` (see [AGENTS.md](AGENTS.md)). The files of a store: [docs/store.md](docs/store.md).
