use xtask::allowed::Allowed;
use xtask::hazards::{self, OR_LISTED, SWALLOWED, UNBOUND_WAIT};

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
        Allowed { place: "crates/one/src/a.rs waits", kind: "join", reason: "a fictional teardown" },
        Allowed { place: "crates/one/src/a.rs swallows", kind: "ok", reason: "a fictional optional value" },
        Allowed { place: "crates/one/src/a.rs elsewhere", kind: "recv", reason: "another function" },
    ];
    let kept: Vec<String> =
        all.iter().filter(|fault| !fault.contains(": join:") && !fault.contains(": ok:")).cloned().collect();
    assert_eq!(hazards::faults(&trees.parsed, &allowed), kept);
    assert_eq!(xtask::allowed::ALLOWED.len(), 0);
}
