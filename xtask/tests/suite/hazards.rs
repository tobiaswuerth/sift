use xtask::allowed::ALLOWED;
use xtask::allowed::Allowed;
use xtask::hazards::{self, OR_LISTED, SWALLOWED, TEARDOWN, UNBOUND_WAIT, UNNEEDED};

use crate::source;

const CODE: &str = "fn waits(rx: Receiver<u8>, pair: Pair, child: Child) {
    let one = rx.recv();
    let two = pair.signal.wait(guard);
    let three = child.join();
    let four = listener.accept();
    let (send, take) = mpsc::channel();
    let link = TcpStream::connect(address);
    let fine = rx.recv_timeout(most);
    let words = parts.join(\", \");
    let near = std::net::TcpStream::connect_timeout(&address, most);
    let mine = crate::link::connect(address);
    let local = channel();
    fn nested() { let skipped = rx.recv(); }
}
fn swallows(read: Result<u8, Failure>) {
    let kept = read.ok();
    let Ok(value) = read else { return };
    if let Ok(value) = read {
        use_it(value);
    }
    if let Ok(value) = read { first(value) } else { second() }
    match read {
        Ok(value) => value,
        Err(_) => 0,
    }
    let fallen = read.unwrap_or_else(|_| 0);
    let named = read.unwrap_or_else(|_ignored| 0);
    let kept_error = read.unwrap_or_else(|error| error.code());
    let pair = read.unwrap_or_else(|(a, b)| a);
    let mapped = read.map(|value| value.ok_or(1));
    let other = read.unwrap_or_else(fallback);
    let called = (make)(1);
    match pair { Err(Kind::Gone) => 1, _ => 2 }
}
";

#[test]
fn a_wait_without_a_deadline_and_an_error_turned_into_nothing_are_named_unless_listed() {
    let sources = [
        source("crates/one/src/a.rs", CODE),
        source("crates/one/tests/suite/main.rs", CODE),
        source("crates/testkit/src/fake.rs", CODE),
        source("xtask/src/b.rs", CODE),
    ];
    let trees = xtask::syntax::parse(&sources);
    let wait =
        |line: usize, kind: &str| format!("crates/one/src/a.rs:{line}: waits: {kind}: {UNBOUND_WAIT}, {OR_LISTED}");
    let swallow =
        |line: usize, kind: &str| format!("crates/one/src/a.rs:{line}: swallows: {kind}: {SWALLOWED}, {OR_LISTED}");
    let all = [
        wait(2, "recv"),
        wait(3, "wait"),
        wait(4, "join"),
        wait(5, "accept"),
        wait(6, "channel"),
        wait(7, "connect"),
        wait(12, "channel"),
        format!("crates/one/src/a.rs:13: nested: recv: {UNBOUND_WAIT}, {OR_LISTED}"),
        swallow(16, "ok"),
        swallow(17, "let Ok else"),
        swallow(18, "if let Ok"),
        swallow(24, "Err(_)"),
        swallow(26, "unwrap_or_else"),
        swallow(27, "unwrap_or_else"),
    ];
    assert_eq!(hazards::faults(&trees.parsed, &[]), all);
    let allowed = [
        Allowed { place: "crates/one/src/a.rs waits", kind: "join", hash: "", reason: "a fictional teardown" },
        Allowed { place: "crates/one/src/a.rs swallows", kind: "ok", hash: "", reason: "a fictional optional value" },
        Allowed { place: "crates/one/src/a.rs elsewhere", kind: "recv", hash: "", reason: "another function" },
    ];
    let mut kept: Vec<String> =
        all.iter().filter(|fault| !fault.contains(": join:") && !fault.contains(": ok:")).cloned().collect();
    kept.push(format!("crates/one/src/a.rs elsewhere recv {UNNEEDED}"));
    assert_eq!(hazards::faults(&trees.parsed, &allowed), kept);
    assert_eq!(ALLOWED.iter().filter(|entry| entry.reason.trim().is_empty()).count(), 0);
}

#[test]
fn an_error_dropped_in_a_drop_is_told_to_pass_through_a_close() {
    let code = "struct Held;\nimpl Drop for Held {\n    fn drop(&mut self) {\n        self.close().ok();\n    }\n}\n";
    let sources = [source("crates/one/src/a.rs", code)];
    let trees = xtask::syntax::parse(&sources);
    assert_eq!(hazards::faults(&trees.parsed, &[]), [format!("crates/one/src/a.rs:4: Held::drop: ok: {TEARDOWN}")]);
    let listed =
        [Allowed { place: "crates/one/src/a.rs Held::drop", kind: "ok", hash: "", reason: "a fictional teardown" }];
    assert_eq!(hazards::faults(&trees.parsed, &listed), Vec::<String>::new());
}

#[test]
fn a_renamed_wait_a_let_chain_a_dropped_result_and_an_unnamed_error_are_named() {
    let text = "use std::sync::mpsc::channel as chan;
fn f(read: Result<u8, Failure>) {
    let (send, take) = chan::<u8>();
    for link in listener.incoming() {}
    let made = command.output();
    if let Ok(done) = read && done > 1 { first(done); }
    match read { Err(..) => 0, Err(_quiet) => 1, Err(kept) => 2, _ => 3 }
    drop(send.send(1));
    drop(guard);
    std::mem::drop(take.recv_timeout(most));
}";
    let sources = [source("crates/one/src/a.rs", text)];
    let trees = xtask::syntax::parse(&sources);
    let named =
        |line: usize, kind: &str, said: &str| format!("crates/one/src/a.rs:{line}: f: {kind}: {said}, {OR_LISTED}");
    assert_eq!(
        hazards::faults(&trees.parsed, &[]),
        [
            named(3, "channel", UNBOUND_WAIT),
            named(4, "incoming", UNBOUND_WAIT),
            named(5, "output", UNBOUND_WAIT),
            named(6, "if let Ok", SWALLOWED),
            named(7, "Err(_)", SWALLOWED),
            named(7, "Err(_)", SWALLOWED),
            named(8, "drop", SWALLOWED),
            named(10, "drop", SWALLOWED),
        ]
    );
}

#[test]
fn a_let_else_that_keeps_an_option_or_binds_the_error_swallows_nothing() {
    let code = "fn f(maybe: Option<u8>, read: Result<u8, Failure>) -> u8 {\n    let Some(found) = maybe else { return 0 };\n    let Err(error) = read else { return found };\n    error.code()\n}\n";
    let sources = [source("crates/one/src/a.rs", code)];
    let trees = xtask::syntax::parse(&sources);
    assert_eq!(hazards::faults(&trees.parsed, &[]), Vec::<String>::new());
}
