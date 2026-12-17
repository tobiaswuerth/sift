# sift 4

A retrieval engine for documents that live elsewhere: it indexes a folder into a store it can rebuild at any time and
answers searches by words and by meaning, citing lines.

```sh
sift --store STORE sync FOLDER        # bring the store in line with the folder; reports each stage
sift --store STORE search "words -not"  # spans that match, within --size characters
sift --store STORE read PATH:3-9      # exactly those lines
sift --store STORE status
```

With `--model FOLDER` (a model folder holding `config.json`, `tokenizer.json` and `model.safetensors`) a sync also
encodes every passage and a search also ranks by meaning. The model runs in `sift-model`, a second binary beside
`sift`; `--worker TOKEN@HOST:PORT` uses one that another machine started with `sift-model --package FOLDER --listen
HOST:PORT --token TOKEN` (not encrypted yet: for a network you trust). Models of the kinds `qwen3` and `modernbert` run.

What it reads today: Markdown (`.md`, `.markdown`), text (`.txt`, `.text`) and JSON Lines (`.jsonl`, `.ndjson`, one
document a record). Quoted phrases and prefixes are refused until the index keeps word positions.

Development: `cargo xtask gate` (see [AGENTS.md](AGENTS.md)). The files of a store: [docs/store.md](docs/store.md).
