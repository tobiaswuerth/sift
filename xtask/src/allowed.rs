pub struct Allowed {
    pub place: &'static str,
    pub kind: &'static str,
    pub reason: &'static str,
}

pub const ALLOWED: &[Allowed] = &[
    Allowed {
        place: "crates/engine/src/engine.rs Engine::drop",
        kind: "ok",
        reason: "a drop cannot pass an error on: Engine::close ends the pool and passes its error on, and a drop \
                 without close still asks the threads to end",
    },
    Allowed {
        place: "crates/sched/src/pool.rs alongside",
        kind: "join",
        reason: "a scope joins its threads in any case, and each job carries a deadline of its own",
    },
    Allowed {
        place: "crates/convert/src/office/archive.rs Archive::open",
        kind: "ok",
        reason: "an entry whose name is no UTF-8 text is no part of an office file: no relationship can name it",
    },
    Allowed {
        place: "crates/engine/src/door.rs found",
        kind: "ok",
        reason: "a door file that cannot be read or understood is no door: the caller starts an engine, whose own \
                 door replaces it",
    },
    Allowed {
        place: "crates/serve/src/host.rs Host::drop",
        kind: "ok",
        reason: "a drop cannot pass an error on: close withdraws the door, ends the listener and passes their errors \
                 on, and a door left behind is found stale by the next caller",
    },
    Allowed {
        place: "crates/serve/src/http/door.rs serve",
        kind: "ok",
        reason: "a connection that breaks is its caller's loss alone: the door goes on for the others, and nobody \
                 is left to tell",
    },
    Allowed {
        place: "crates/serve/src/http/door.rs Tcp::arrive",
        kind: "accept",
        reason: "the door waits for its next caller as long as it is open; close ends the wait",
    },
    Allowed {
        place: "crates/serve/src/http/door.rs next_stream",
        kind: "Err(_)",
        reason: "an accept that fails, as when the machine is out of handles, is tried again after a pause: the \
                 door must outlast it",
    },
    Allowed {
        place: "crates/serve/src/http/door.rs Listening::drain",
        kind: "ok",
        reason: "the drain has a deadline of its own, and connections still open when it passes are closed with \
                 the runtime",
    },
    Allowed {
        place: "crates/serve/src/mcp.rs serve",
        kind: "drop",
        reason: "the wait for calls in flight has a deadline of its own and hands back the lock, not an error",
    },
    Allowed {
        place: "crates/cli/src/words.rs say",
        kind: "ok",
        reason: "the last words go to standard error, and a write to it that fails has nowhere left to be told",
    },
    Allowed {
        place: "crates/store/src/spool.rs Spool::drop",
        kind: "ok",
        reason: "a drop cannot pass an error on: pour removes the file and passes its error on, and what a failed \
                 write leaves is swept when the store is opened",
    },
    Allowed {
        place: "crates/infer/src/serve.rs listen",
        kind: "incoming",
        reason: "the worker accepts callers for as long as it runs; the program ends it, as the HTTP door does",
    },
];

pub const GLOBALS: &[Allowed] = &[Allowed {
    place: "crates/testkit/src/runtime.rs SHARED",
    kind: "OnceLock",
    reason: "ONNX Runtime allows one environment per process, so the tests of one process share one Runtime, \
                 opened on first use and held until the test program ends",
}];

pub const BOUNDS: &[Allowed] = &[
    Allowed {
        place: "crates/core/src/rows.rs RowSet",
        kind: "words",
        reason: "a bitset of one bit per segment row, allocated when the segment is opened and sized by the segment's rows: input size",
    },
    Allowed {
        place: "crates/core/src/text.rs Converted",
        kind: "starts",
        reason: "one entry per line of a document being converted, bounded by the 64 MiB document read and dropped after the segment is built: call life",
    },
    Allowed {
        place: "crates/core/src/text.rs Converted",
        kind: "blocks",
        reason: "one entry per block of a document being converted, bounded by the 64 MiB document read and dropped after the segment is built: call life",
    },
    Allowed {
        place: "crates/engine/src/config.rs Config",
        kind: "collections",
        reason: "one entry per collection in sift.json, the size of the configuration read at start, each name at most MOST_NAME",
    },
    Allowed {
        place: "crates/engine/src/jobs.rs SyncJob",
        kind: "stages",
        reason: "one report per stage of the sync and meaning chains, fixed by WORD_STAGES and MEANING_STAGES while the job lives",
    },
    Allowed {
        place: "crates/engine/src/jobs.rs Jobs",
        kind: "held",
        reason: "one job per configured collection, at most the names in sift.json, reused across syncs",
    },
    Allowed {
        place: "crates/engine/src/reply.rs Synced",
        kind: "skipped_files",
        reason: "a clone of the sync report, held to MOST_NAMED entries by the report that made it",
    },
    Allowed {
        place: "crates/engine/src/reply.rs Synced",
        kind: "failed",
        reason: "a clone of the sync report, held to MOST_NAMED entries by the report that made it",
    },
    Allowed {
        place: "crates/engine/src/reply.rs Synced",
        kind: "lost",
        reason: "a clone of the sync report, held to MOST_NAMED entries by the report that made it",
    },
    Allowed {
        place: "crates/engine/src/reply.rs Synced",
        kind: "dropped_fields",
        reason: "one entry per source path that dropped fields in one sync, bounded by the source tree: input size",
    },
    Allowed {
        place: "crates/engine/src/setup.rs Setup",
        kind: "local",
        reason: "one opened collection per configured folder collection in sift.json, the size of the configuration, rebuilt when it changes",
    },
    Allowed {
        place: "crates/index/src/collection.rs Collection",
        kind: "issued",
        reason: "only snapshots still held by a reader, pruned on forsake and publish and bounded by readers alive: call life",
    },
    Allowed {
        place: "crates/index/src/collection.rs Collection",
        kind: "pending",
        reason: "names of files placed or promoted for the live manifest, released on discard, publish or a failed place and bounded by input and work in flight",
    },
    Allowed {
        place: "crates/index/src/columns.rs Columns",
        kind: "fields",
        reason: "one entry per column field in the segment file, bounded by the segment's input",
    },
    Allowed {
        place: "crates/index/src/rows.rs Rows",
        kind: "firsts",
        reason: "one offset per segment row, bounded by the segment's rows in the store file: input size",
    },
    Allowed {
        place: "crates/index/src/rows.rs Rows",
        kind: "places",
        reason: "read lazily only for placed rows, bounded by the segment's rows in the store file: input size",
    },
    Allowed {
        place: "crates/index/src/segment.rs Cut",
        kind: "terms",
        reason: "weighted terms of one passage cut from a document, bounded by the 64 MiB document and dropped when the segment is built: call life",
    },
    Allowed {
        place: "crates/index/src/segment.rs Derived",
        kind: "fields",
        reason: "fields of one document being derived, bounded by the 64 MiB document and its front matter: call life",
    },
    Allowed {
        place: "crates/index/src/segment.rs Derived",
        kind: "cuts",
        reason: "one cut per passage of one document, bounded by the 64 MiB document: call life",
    },
    Allowed {
        place: "crates/index/src/snapshot.rs Part",
        kind: "vectors",
        reason: "one entry per vector file attached to a segment part in the manifest: input size",
    },
    Allowed {
        place: "crates/index/src/snapshot.rs Part",
        kind: "converts",
        reason: "one entry per converter recorded on the segment in the manifest: input size",
    },
    Allowed {
        place: "crates/index/src/snapshot.rs Snapshot",
        kind: "parts",
        reason: "one part per segment in the manifest, opened once and never grown while the snapshot is held: input size",
    },
    Allowed {
        place: "crates/index/src/snapshot.rs Snapshot",
        kind: "damaged",
        reason: "one entry per damaged file left out of the manifest, bounded by the manifest's files: input size",
    },
    Allowed {
        place: "crates/index/src/sorted.rs Sorted",
        kind: "heads",
        reason: "one head per 128-row range of the sorted section, sized by the rows in the store file: input size",
    },
    Allowed {
        place: "crates/index/src/words.rs Words",
        kind: "blocks",
        reason: "one block head per block of the lex file, sized by the file's rows: input size",
    },
    Allowed {
        place: "crates/model/src/formula.rs Formula",
        kind: "inputs",
        reason: "the model recipe's inputs, read from package.json and limited to MOST_INPUTS in the same module",
    },
    Allowed {
        place: "crates/sched/src/chain.rs Chain",
        kind: "specs",
        reason: "one spec per stage of the plan, fixed when the chain is built, at most plan.rooms.len()",
    },
    Allowed {
        place: "crates/sched/src/signal.rs PoolState",
        kind: "urgent",
        reason: "one entry per job of an urgent pool call in flight, bounded by the call's jobs and its deadline: call life",
    },
    Allowed {
        place: "crates/sched/src/signal.rs PoolState",
        kind: "bulk",
        reason: "one entry per chain running on the pool, bounded by active sync, meaning and search chains: call life",
    },
    Allowed {
        place: "crates/sched/src/signal.rs PoolState",
        kind: "alive",
        reason: "one entry per thread of the pool, fixed by the engine's threads option at start: input size",
    },
    Allowed {
        place: "crates/sched/src/stage.rs Stage",
        kind: "queue",
        reason: "units queued on one stage of a chain, bounded by the work fed from the source or snapshot and drained before the chain ends: call life",
    },
    Allowed {
        place: "crates/sched/src/stage.rs Stages",
        kind: "0",
        reason: "one stage per room of the plan, fixed when the chain is built, at most plan.rooms.len()",
    },
    Allowed {
        place: "crates/store/src/cache.rs Lru",
        kind: "blocks",
        reason: "bounded by the Cache's byte budget, a constant of the collection and home that built it: eviction runs until bytes <= budget",
    },
    Allowed {
        place: "crates/store/src/cache.rs Lru",
        kind: "order",
        reason: "one key per resident block, kept equal to Lru.blocks and bounded by the Cache's byte budget",
    },
    Allowed {
        place: "crates/store/src/catalog.rs Layer",
        kind: "blocks",
        reason: "one path block per catalog block in the layer file, bounded by the layer's rows and file size: input size",
    },
    Allowed {
        place: "crates/store/src/catalog.rs Layer",
        kind: "hashed",
        reason: "one content block per content block in the catalog file, bounded by the file's content count: input size",
    },
    Allowed {
        place: "crates/store/src/catalog.rs Catalog",
        kind: "layers",
        reason: "one layer per catalog file, held to at most MOST_LAYERS in the same module: input size",
    },
    Allowed {
        place: "crates/store/src/manifest.rs Segment",
        kind: "parts",
        reason: "one attached vector part per vector file of the segment in the manifest: input size",
    },
    Allowed {
        place: "crates/store/src/manifest.rs Segment",
        kind: "converts",
        reason: "one converter per conversion recorded in the manifest for the segment: input size",
    },
    Allowed {
        place: "crates/store/src/manifest.rs Manifest",
        kind: "segments",
        reason: "one segment per segment recorded in the manifest file: input size",
    },
    Allowed {
        place: "crates/store/src/manifest.rs Manifest",
        kind: "catalogs",
        reason: "one layered catalog per catalog file recorded in the manifest, bounded by MOST_LAYERS in catalog",
    },
    Allowed {
        place: "crates/store/src/sieve.rs Sieve",
        kind: "words",
        reason: "the bitset of the catalog's paths section, sized by the catalog file: input size",
    },
    Allowed {
        place: "crates/sync/src/marks.rs Sheet",
        kind: "words",
        reason: "one bit per row of one catalog layer, sized when the sync starts from the snapshot's row counts: input size",
    },
    Allowed {
        place: "crates/sync/src/marks.rs Marks",
        kind: "sheets",
        reason: "one sheet per catalog layer of the snapshot, sized by the snapshot: input size",
    },
    Allowed {
        place: "crates/sync/src/meaning.rs Stored",
        kind: "signs",
        reason: "one sign bit per vector dimension of a passage, fixed by the model's width: input size",
    },
    Allowed {
        place: "crates/sync/src/meaning.rs Stored",
        kind: "codes",
        reason: "one code byte per vector dimension of a passage, fixed by the model's width: input size",
    },
    Allowed {
        place: "crates/sync/src/meaning.rs Pass",
        kind: "done",
        reason: "one entry per encoded passage of the current meaning call, bounded by the snapshot's unencoded rows: call life",
    },
    Allowed {
        place: "crates/sync/src/run.rs Done",
        kind: "sealed",
        reason: "the segments sealed during one sync, bounded by the input source: call life",
    },
    Allowed {
        place: "crates/sync/src/run.rs Done",
        kind: "entries",
        reason: "the catalog entries of one sync, bounded by the input source: call life",
    },
    Allowed {
        place: "crates/sync/src/run.rs Done",
        kind: "finals",
        reason: "the final-row entries of one sync, bounded by the input source: call life",
    },
    Allowed {
        place: "crates/sync/src/run.rs Pending",
        kind: "ready",
        reason: "ready documents waiting for one segment batch, held near plan.segment_rows and one document's passages: input size",
    },
    Allowed {
        place: "crates/sync/src/run.rs Failed",
        kind: "kept",
        reason: "held to MOST_NAMED entries by remember in run.rs; the count carries the total",
    },
    Allowed {
        place: "crates/sync/src/run.rs DroppedFields",
        kind: "firsts",
        reason: "one entry per source path that dropped a field in one sync, bounded by the source tree: input size",
    },
    Allowed {
        place: "crates/sync/src/claims.rs Claims",
        kind: "held",
        reason: "the contents being read, converted or built and those of segments not yet published, which the rooms of the stages bound, released with each publish; a failed conversion keeps its reason for the run: call life",
    },
    Allowed {
        place: "crates/sync/src/run.rs Run",
        kind: "folding",
        reason: "folds in flight, held to MOST_FOLDS by folds() in sync.rs: call life",
    },
    Allowed {
        place: "crates/sync/src/run.rs Run",
        kind: "fixed",
        reason: "segment ids fixed by forbidden folds during one sync, bounded by the snapshot's segments: input size",
    },
    Allowed {
        place: "crates/sync/src/run.rs Run",
        kind: "folders",
        reason: "folder hashes visited during one sync, bounded by the source tree's folders: input size",
    },
    Allowed {
        place: "crates/sync/src/run.rs Run",
        kind: "records",
        reason: "record path hashes seen during one sync, bounded by the source tree's records: input size",
    },
    Allowed {
        place: "crates/sync/src/run.rs Run",
        kind: "addresses",
        reason: "record address hashes seen during one sync, bounded by the source tree's records: input size",
    },
    Allowed {
        place: "crates/sync/src/run.rs Run",
        kind: "kept",
        reason: "path prefixes kept during one sync, bounded by the source tree's paths: input size",
    },
    Allowed {
        place: "crates/sync/src/run.rs Run",
        kind: "skipped",
        reason: "held to MOST_NAMED entries by remember and skip in run.rs; the count carries the total",
    },
];
