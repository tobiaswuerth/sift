#[derive(Clone, Copy)]
pub struct Allowed {
    pub place: &'static str,
    pub kind: &'static str,
    pub hash: &'static str,
    pub reason: &'static str,
}

pub const ALLOWED: &[Allowed] = &[
    Allowed {
        place: "crates/core/src/text.rs present",
        kind: "ok",
        hash: "cc6450e7b85b571b258ccb91f802eb3c",
        reason: "the bytes are asked whether they are text in the encoding their mark names: which byte is not, is \
                 told to nobody",
    },
    Allowed {
        place: "crates/engine/src/engine.rs Engine::drop",
        kind: "ok",
        hash: "1f2d4c6e57023680e9cdfb0918b5aa19",
        reason: "a drop cannot pass an error on: Engine::close ends the pool and passes its error on, and a drop \
                 without close still asks the threads to end",
    },
    Allowed {
        place: "crates/sched/src/pool.rs alongside",
        kind: "join",
        hash: "f00f06c06ab13c1a7e627268658acca6",
        reason: "a scope joins its threads in any case, and each job carries a deadline of its own",
    },
    Allowed {
        place: "crates/engine/src/door.rs found",
        kind: "ok",
        hash: "89d75633460e1fef6c28aa48baedac0a",
        reason: "a door file that cannot be read or understood is no door: the caller starts an engine, whose own \
                 door replaces it",
    },
    Allowed {
        place: "crates/serve/src/host.rs Host::drop",
        kind: "ok",
        hash: "cf3e43c10e09078b038ffca5931a5597",
        reason: "a drop cannot pass an error on: close withdraws the door, ends the listener and passes their errors \
                 on, and a door left behind is found stale by the next caller",
    },
    Allowed {
        place: "crates/serve/src/host.rs named_guard",
        kind: "Err(_)",
        hash: "7c6f8dd5f9e08323f85a3ed69c30ced0",
        reason: "why the tokens cannot be read names the home's path, which a network caller must not learn: the \
                 caller hears only that tokens cannot be checked, and status tells the operator the cause",
    },
    Allowed {
        place: "crates/serve/src/http/connection.rs Connection::serve",
        kind: "ok",
        hash: "ec920081255f062de033bc684b1cd8ff",
        reason: "a connection that breaks is its caller's loss alone: the door goes on for the others, and nobody \
                 is left to tell",
    },
    Allowed {
        place: "crates/start/src/launch.rs reap",
        kind: "wait",
        hash: "e5cbf790aa8d2b8b7fcc884d7eb30f79",
        reason: "the thread does nothing but take an ended program out of the system's table: it ends with that \
                 program or with its own, nobody waits for it, and whether the start worked was told before",
    },
    Allowed {
        place: "crates/start/src/launch.rs reap",
        kind: "drop",
        hash: "e5cbf790aa8d2b8b7fcc884d7eb30f79",
        reason: "the thread does nothing but take an ended program out of the system's table: it ends with that \
                 program or with its own, nobody waits for it, and whether the start worked was told before",
    },
    Allowed {
        place: "crates/serve/src/http/door.rs Tcp::arrive",
        kind: "accept",
        hash: "86ba4fda38f9f3d26acca38c4ba42cc3",
        reason: "the door waits for its next caller as long as it is open; close ends the wait",
    },
    Allowed {
        place: "crates/serve/src/http/door.rs next_stream",
        kind: "Err(_)",
        hash: "4015ca961627c3ab404d20558308378d",
        reason: "an accept that fails, as when the machine is out of handles, is tried again after a pause: the \
                 door must outlast it",
    },
    Allowed {
        place: "crates/serve/src/http/door.rs Listening::drain",
        kind: "ok",
        hash: "8c637719197170a85c9b0b2c9745441d",
        reason: "the drain has a deadline of its own, and connections still open when it passes are closed with \
                 the runtime",
    },
    Allowed {
        place: "crates/cli/src/words.rs say",
        kind: "ok",
        hash: "968d44f761a09c9436a85387ce4dc6fe",
        reason: "the last words go to standard error, and a write to it that fails has nowhere left to be told",
    },
    Allowed {
        place: "crates/store/src/spool.rs Spool::drop",
        kind: "ok",
        hash: "badaa95a5b634c9120552a093e93e2e5",
        reason: "a drop cannot pass an error on: pour removes the file and passes its error on, and what a failed \
                 write leaves is swept when the store is opened",
    },
    Allowed {
        place: "crates/infer/src/listening.rs ModelDoor::serve",
        kind: "incoming",
        hash: "420182aa10e782ae84cc1476a5ccc35c",
        reason: "the worker accepts callers for as long as it runs; the program ends it, as the HTTP door does",
    },
    Allowed {
        place: "crates/infer/src/pack/place.rs PackingPlace::run",
        kind: "ok",
        hash: "682e717da8f3e1850aff630c986c3bf9",
        reason: "a staging place that cannot be erased after its run does not undo what the run made: the next run \
                 that takes the place erases it first, or passes it over",
    },
    Allowed {
        place: "crates/infer/src/seats.rs CallerSeats::make_room",
        kind: "ok",
        hash: "e149eeb172bba53aa9ace1159818807d",
        reason: "the caller that waited longest without a greeting is hung up on to make room; a shutdown fails \
                 only where that connection has gone already",
    },
    Allowed {
        place: "crates/infer/src/tether.rs Tethered::piece",
        kind: "recv",
        hash: "dfc333416c89c79ba2218395ff883787",
        reason: "a worker waits for what its caller says next for as long as the caller is there: the end of the \
                 input ends the wait, and the tether ends the program once the caller is gone",
    },
];

pub const GLOBALS: &[Allowed] = &[Allowed {
    place: "crates/testkit/src/runtime.rs SHARED",
    kind: "OnceLock",
    hash: "3c43744297c36dcfb920c6f4df18d304",
    reason: "ONNX Runtime allows one environment per process, so the tests of one process share one Runtime, \
                 opened on first use and held until the test program ends",
}];
