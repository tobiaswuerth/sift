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
        place: "crates/convert/src/archive.rs Archive::open",
        kind: "ok",
        reason: "an entry whose name is no UTF-8 text is no part of an office file: no relationship can name it; \
                 a zip's reader leaves it out until names in older code pages are read",
    },
    Allowed {
        place: "crates/convert/src/pdf.rs PdfLibrary::read",
        kind: "Err(_)",
        reason: "a page that cannot be loaded or read is counted among the pages without text, which the document's \
                 field reports: one bad page does not fail the file",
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
        place: "crates/serve/src/host.rs named_guard",
        kind: "Err(_)",
        reason: "why the tokens cannot be read names the home's path, which a network caller must not learn: the \
                 caller hears only that tokens cannot be checked, and status tells the operator the cause",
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
