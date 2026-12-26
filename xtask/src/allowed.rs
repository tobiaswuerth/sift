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
        hash: "622ea16195623f61d65b9240078a7a02",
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
        place: "crates/serve/src/http/connection.rs aside",
        kind: "await",
        hash: "e5d8a64928e3ec4cf79d41b951e46fc5",
        reason: "awaits work on a blocking thread, which ends with the work itself: the check of a token reads one \
                 file of the home, as any read of a file does, and the handler's call is awaited by called() under \
                 unless(), which leaves it when the door leaves",
    },
    Allowed {
        place: "crates/search/src/placed.rs range",
        kind: "_ =>",
        hash: "dbaf723d38d09dad352565de8bead577",
        reason: "a token that is no range of lines is no place: place_token() then reads it as a sheet without \
                 rows or refuses it, and why a number did not parse would tell the caller nothing more",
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
        place: "crates/serve/src/http/door.rs Listening::drain",
        kind: "await",
        hash: "8c637719197170a85c9b0b2c9745441d",
        reason: "the places are awaited inside the future that the same function runs under the drain's timeout",
    },
    Allowed {
        place: "crates/serve/src/http/door.rs Listening::stop",
        kind: "await",
        hash: "a8610f5109eac1790dd5eab67311d6fd",
        reason: "every task was aborted before it is awaited, and an aborted task ends at its next await, which \
                 the accept it waits in is",
    },
    Allowed {
        place: "crates/cli/src/words.rs say",
        kind: "ok",
        hash: "82a94d945d1c402a787f48f9666ab39b",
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
        hash: "cf6a3fd2322a75986c361d63614a1f37",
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
    Allowed {
        place: "crates/convert/src/main.rs main",
        kind: "drop",
        hash: "f00088d03ca24bec1e329834804d0953",
        reason: "the line goes to standard error, the last place this program has to tell anyone: that nobody \
                 reads it changes nothing, and the exit code says that it failed",
    },
    Allowed {
        place: "crates/infer/src/main.rs main",
        kind: "drop",
        hash: "b7f570b6975a4dba1c7ed8f75c6589ed",
        reason: "the line goes to standard error and the report to the engine, the last places this program has \
                 to tell anyone: that nobody reads them changes nothing, and the exit code says that it failed",
    },
    Allowed {
        place: "crates/convert/src/notebook.rs parse",
        kind: "or_else",
        hash: "50fef5d70fd1916de01c696e7fffd6a1",
        reason: "the same bytes are read once more without the numbers that no float holds: the error of that \
                 reading is passed on, and the first one is told by nothing else",
    },
    Allowed {
        place: "crates/convert/src/pdf.rs printed",
        kind: "map_or",
        hash: "73844893041ce15621d6b69904e44b9d",
        reason: "a letter whose place the PDF library cannot tell lies nowhere on the page: it is left out like a \
                 blank",
    },
    Allowed {
        place: "crates/convert/src/pdf/filled.rs visible",
        kind: "map_or",
        hash: "9334a4d486a1946a351f87da62f5eee8",
        reason: "a field whose place the PDF library cannot tell is seen nowhere on the page",
    },
    Allowed {
        place: "crates/convert/src/pdf/objects.rs place",
        kind: "map_or",
        hash: "ec8fd016aaf1407a313dbfe2d3b347cf",
        reason: "an object whose bounds the PDF library cannot tell counts as large as what is seen around it, so \
                 that it is not lost",
    },
    Allowed {
        place: "crates/convert/src/pdf/objects.rs visit_stamp",
        kind: "map_or",
        hash: "3fb38bf997d7d4613eca74e123bbb64f",
        reason: "an object of a stamp whose bounds the PDF library cannot tell adds nothing to the stamp's frame",
    },
    Allowed {
        place: "crates/convert/src/pdf/objects.rs visit_stamp",
        kind: "let Ok else",
        hash: "3fb38bf997d7d4613eca74e123bbb64f",
        reason: "a stamp whose place the PDF library cannot tell is seen nowhere on the page",
    },
    Allowed {
        place: "crates/convert/src/worker.rs leave",
        kind: "drop",
        hash: "a2d8af3a254e1503ab647928a8cf79be",
        reason: "a goodbye to a worker that is stopped right after: one that does not hear it is ended all the \
                 same",
    },
    Allowed {
        place: "crates/convert/src/worker.rs read_answers",
        kind: "send",
        hash: "83da726e1c13834d68169739050b55e6",
        reason: "the thread of the worker's answers waits while ANSWER_QUEUE of them lie untaken: the wait ends \
                 when one is taken, or when the other end is dropped with the worker",
    },
    Allowed {
        place: "crates/convert/src/worker.rs stop",
        kind: "unwrap_or_default",
        hash: "06bd575b6e785d15aa4fdd7231b3a294",
        reason: "a process that cannot be killed has ended already, and the tries after it ask whether it did",
    },
    Allowed {
        place: "crates/core/src/filter.rs value_order",
        kind: "if let Ok",
        hash: "8044a8c0dc6618766a25c247d51ff2ea",
        reason: "a text that is no such number is no error: the two are compared as days or as words then",
    },
    Allowed {
        place: "crates/encode/src/ends.rs kill",
        kind: "unwrap_or_default",
        hash: "b83747b3e95cdc3319a9edcbff8da02b",
        reason: "a process that cannot be killed has ended already, and `await_death` asks whether it did",
    },
    Allowed {
        place: "crates/engine/src/account.rs needed",
        kind: "unwrap_or",
        hash: "a5791ca59fea40004079ecfcd13e75d5",
        reason: "the account is advice to the models that start first: a package whose need cannot be read, or not \
                 within the deadline, has nothing kept free for it, and its own load says why it cannot be read or \
                 that it found no room",
    },
    Allowed {
        place: "crates/engine/src/reading.rs Readings::pages_at",
        kind: "let Ok else",
        hash: "de94a25b37db92fd6048bccb4e3d859c",
        reason: "a collection whose store cannot be opened has no pages to read: `status` and its sync say why it \
                 cannot",
    },
    Allowed {
        place: "crates/engine/src/setup.rs kept",
        kind: "if let Ok",
        hash: "4486a40f9c4e4a9420cfb9ae635add43",
        reason: "asked is whether the collection was open: one whose store cannot be opened keeps its fault in the \
                 setup, where the listing names it",
    },
    Allowed {
        place: "crates/infer/src/program.rs room",
        kind: "drop",
        hash: "b19c5e078ed6cfea596cb4774611e916",
        reason: "the line goes to standard error, the last place this program has to tell anyone: the model runs \
                 on all the same",
    },
    Allowed {
        place: "crates/infer/src/scanning.rs ScanPreparing::after_describer",
        kind: "unwrap_or",
        hash: "139af336b35c30ec3e895adb07d7a49e",
        reason: "the account is advice to the models that start first: a package whose need cannot be read, or not \
                 within the deadline, has nothing kept free for it, and its own load says why it cannot be read or \
                 that it found no room",
    },
    Allowed {
        place: "crates/infer/src/tether.rs hand_on",
        kind: "send",
        hash: "8585c97e1932dc77abc5a43e0e26c624",
        reason: "the thread of the input waits while PIECES_AHEAD pieces lie untaken: the wait ends when one is \
                 taken, or when the other end is dropped with the work",
    },
    Allowed {
        place: "crates/infer/src/tether.rs CutOff::say",
        kind: "drop",
        hash: "c78ad83e73ca8b7f3a49f552b6b7ebe2",
        reason: "the line goes to the log of a program that is about to end: there is nobody left to tell that it \
                 could not be written",
    },
    Allowed {
        place: "crates/infer/src/tether.rs tethered",
        kind: "send",
        hash: "b32303f249e4fbf962d81f8dab97af06",
        reason: "the thread's one message: the channel holds one and nothing was sent before, so it never waits",
    },
    Allowed {
        place: "crates/infer/src/tether.rs tethered",
        kind: "drop",
        hash: "b32303f249e4fbf962d81f8dab97af06",
        reason: "the message fails only where the program has stopped waiting for the work, which the tether \
                 decides",
    },
    Allowed {
        place: "crates/search/src/lookup.rs tried",
        kind: "if let Ok",
        hash: "e2913d66f30db87071a21d93e96d71c0",
        reason: "a try that failed goes back with its error: beside it only an answer is kept, for a later try \
                 that finds less",
    },
    Allowed {
        place: "crates/serve/src/http/connection.rs discard",
        kind: "while let Ok",
        hash: "d60459b83f91a3c6f3fb2cc19d99994f",
        reason: "the rest of a refused body is thrown away so that the caller reads the refusal: a body that \
                 breaks off is at its end",
    },
    Allowed {
        place: "crates/serve/src/http/door.rs Entrance::admitted",
        kind: "or_else",
        hash: "e0d5caf5a49bdfe0ad751934be73a2df",
        reason: "a caller that finds no place gets one among those that are told to come back, and an error there \
                 is passed on",
    },
    Allowed {
        place: "crates/start/src/launch.rs cut",
        kind: "unwrap_or_default",
        hash: "32dd0c3b63ed0a46d370c22e8e9d70ee",
        reason: "a process that cannot be killed has ended already, and the wait after it asks whether it did",
    },
    Allowed {
        place: "crates/start/src/launch.rs spawn",
        kind: "unwrap_or_default",
        hash: "cd6c5b5eb1d9ca0fbb2bd7e9f5a409f2",
        reason: "the error passed on is why the cap could not be set: a process that cannot be killed has ended \
                 already",
    },
];

pub const GLOBALS: &[Allowed] = &[Allowed {
    place: "crates/testkit/src/runtime.rs SHARED",
    kind: "OnceLock",
    hash: "3c43744297c36dcfb920c6f4df18d304",
    reason: "ONNX Runtime allows one environment per process, so the tests of one process share one Runtime, \
                 opened on first use and held until the test program ends",
}];
