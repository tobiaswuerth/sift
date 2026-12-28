use xtask::allowed::ALLOWED;
use xtask::allowed::Allowed;
use xtask::allowed_models::ALLOWED_OF_MODELS;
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
        wait(7, "connect"),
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
    let listed = ALLOWED.iter().chain(ALLOWED_OF_MODELS);
    assert_eq!(listed.filter(|entry| entry.reason.trim().is_empty()).count(), 0);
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
            named(4, "incoming", UNBOUND_WAIT),
            named(5, "output", UNBOUND_WAIT),
            named(6, "if let Ok", SWALLOWED),
            named(7, "Err(_)", SWALLOWED),
            named(7, "Err(_)", SWALLOWED),
            named(8, "drop", SWALLOWED),
            named(8, "send", UNBOUND_WAIT),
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

pub(super) fn told(text: &str) -> Vec<String> {
    let sources = [source("crates/one/src/a.rs", text)];
    let trees = xtask::syntax::parse(&sources);
    hazards::faults(&trees.parsed, &[])
}

pub(super) fn named(function: &str, found: &[(usize, &str)], said: &str) -> Vec<String> {
    let shown =
        |(line, kind): &(usize, &str)| format!("crates/one/src/a.rs:{line}: {function}: {kind}: {said}, {OR_LISTED}");
    found.iter().map(shown).collect()
}

#[test]
fn a_wait_is_named_through_its_type_as_a_value_over_a_receiver_and_inside_a_macro() {
    let text = "use std::process::Command;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::{self, JoinHandle};
struct Held { arrivals: Receiver<u8>, sent: SyncSender<u8> }
fn f(taking: Receiver<u8>, held: Held, asked: Option<Receiver<u8>>) {
    held.sent.send(1);
    for one in &taking {}
    for one in held.arrivals.iter() {}
    let all = move |rest: Receiver<u8>| rest.into_iter().count();
    let (giving, last) = sync_channel(4);
    for one in (last) {}
    Command::new(\"tar\").status();
    thread::park();
    Receiver::recv(&taking);
    running.into_iter().map(JoinHandle::join);
    std::process::Child::wait_with_output(child);
    std::os::unix::net::UnixStream::connect(address);
    signal.wait_while(held, pending);
    if matches!(child.wait(), Kept::Whole) {}
    format!(\"{}\", child.wait_with_output());
    parts.iter().map(Path::join);
    let near = (Path::join(one, two), PathBuf::join(one, two), waits::join(one));
    for one in parts.iter() {}
    for one in held.parts {}
    let (one, two) = (3, 4);
    link.send(1, 2);
    one.join(two);
}";
    let expected = [
        (6, "send"),
        (7, "for"),
        (8, "iter"),
        (9, "into_iter"),
        (11, "for"),
        (12, "status"),
        (13, "park"),
        (14, "recv"),
        (15, "join"),
        (16, "wait_with_output"),
        (17, "connect"),
        (18, "wait_while"),
        (19, "wait"),
        (20, "wait_with_output"),
    ];
    assert_eq!(told(text), named("f", &expected, UNBOUND_WAIT));
}

#[test]
fn a_status_is_a_wait_only_where_programs_are_started() {
    assert_eq!(told("fn f(answer: &Answer) -> u16 { answer.status() }"), Vec::<String>::new());
}

const ANSWERS: &str = "type Answer = Result<u8, Fault>;
fn asked() -> Answer { one() }
fn tried() -> io::Result<()> { two() }
fn mixed() -> Answer { one() }
mod other { type Row = u8; fn mixed() -> u8 { 1 } fn take() -> Answer { one() } }
";

#[test]
fn an_error_bound_to_a_name_and_never_looked_at_is_named() {
    let text = "fn f(sender: &Sender) {
    let sent = asked();
    first();
    drop(sent);
    let _told = tried();
    let _said: io::Result<()> = writeln!(log, \"said\").and_then(|()| log.flush());
    let ended = match one { Some(_) => tried(), None => Ok(()) };
    std::mem::drop(ended);
    let flushed = { first(); log.flush() };
    drop(flushed);
    let chosen = if one { asked() } else { Ok(1) };
    drop(chosen);
    let awaited = (async_one().await);
    drop(awaited);
    let other = tried().await;
    drop(other);
    drop((first(), 1));
    drop([&log.flush()]);
    drop((writeln!(log, \"said\")));
}";
    let expected = [
        (7, "drop"),
        (10, "let _"),
        (11, "let _"),
        (12, "drop"),
        (14, "drop"),
        (16, "drop"),
        (20, "drop"),
        (22, "drop"),
        (23, "drop"),
        (24, "drop"),
    ];
    let mut found = told(&[ANSWERS, text].concat());
    let mut wanted = named("f", &expected, SWALLOWED);
    found.sort();
    wanted.sort();
    assert_eq!(found, wanted);
}

#[test]
fn a_result_that_is_looked_at_and_a_value_that_is_none_may_be_dropped() {
    let text = "fn f(held: &Held) {
    let looked = tried();
    if looked.is_err() { second(); }
    drop(looked);
    let _guard = locked(&held);
    let guard = locked(&held);
    drop(guard);
    let _either = mixed();
    let taken = held.take();
    drop(taken);
    let _shown = format!(\"{}\", one);
    let _called = (make)(1);
    let kept = tried()?;
    drop(kept);
    let _number = 7;
    let later;
    let (_one, _two) = tried();
}";
    assert_eq!(told(&[ANSWERS, text].concat()), Vec::<String>::new());
}

#[test]
fn an_error_passed_over_on_the_way_to_another_value_is_named() {
    let text = "fn asked() -> Result<u8, Fault> { one() }
fn f(read: Result<u8, Fault>) {
    read.or_else(|_| second());
    read.map_or_else(|_ignored| 0, |held| held);
    parts.filter_map(Result::ok).map(Result::unwrap_or_default);
    asked().unwrap_or(0);
    asked().map(|one| one).unwrap_or_default();
    log.flush().map_or(1, |()| 2);
    if let Some(Ok(piece)) = held.next() { first(piece); }
    if let (true, &Ok(piece)) = (one, &two) { first(piece); }
    while let Ok(piece) = held.next() { first(piece); }
    while let Some((Ok(_piece))) = held.next() {}
    let Some(Ok(piece)) = held.next() else { return };
    if matches!(read, Err(_)) {}
    text.parse::<u8>().map_or_else(|_| 0, |number| number);
    u8::try_from(one).map(|number| number).unwrap_or(0);
    one.try_into().unwrap_or_default();
    held.first().unwrap_or(0);
    (asked)(1).unwrap_or(0);
    read.or_else(|| second());
    read.or_else(|error| third(error));
    read.is_ok_and(|held| held > 1);
    while let Some(piece) = held.next() {}
    if let Some(Ok(piece)) = held.next() { first(piece); } else { second(); }
    parts.map(Result::is_err).map(Option::unwrap_or_default);
}";
    let expected = [
        (3, "or_else"),
        (4, "map_or_else"),
        (5, "ok"),
        (5, "unwrap_or_default"),
        (6, "unwrap_or"),
        (7, "unwrap_or_default"),
        (8, "map_or"),
        (9, "if let Ok"),
        (10, "if let Ok"),
        (11, "while let Ok"),
        (12, "while let Ok"),
        (13, "let Ok else"),
        (14, "Err(_)"),
    ];
    assert_eq!(told(text), named("f", &expected, SWALLOWED));
}

#[test]
fn a_held_future_a_result_given_to_nothing_and_a_wildcard_arm_are_named() {
    let text = "type Reply = Answer;
type Answer = Result<u8, Failure>;
async fn f(running: JoinHandle<u8>, read: Result<u8, Failure>, gate: &Semaphore) {
    let ended = running.await;
    let place = gate.acquire().await;
    let timed = timeout(MOST, gate.acquire()).await;
    let inner = timeout(MOST, async { gate.changed().await }).await;
    let called = serve(gate).await;
    _ = stored();
    let written = stored();
    let told = stored();
    drop((written, told));
    match read { Ok(value) => value, _ => 0 }
    let typed = read.unwrap_or_else(|_: Failure| 0);
    match read { Ok(value) => value, Result::Err(_) => 0 }
    SyncSender::send(&pieces, one);
    Command::status(&mut command);
    _ = plain();
}
fn stored() -> Reply { Ok(1) }
fn plain() -> u8 { 1 }";
    let sources = [source("crates/one/src/a.rs", text)];
    let trees = xtask::syntax::parse(&sources);
    let named =
        |line: usize, kind: &str, said: &str| format!("crates/one/src/a.rs:{line}: f: {kind}: {said}, {OR_LISTED}");
    let mut found = hazards::faults(&trees.parsed, &[]);
    found.sort();
    let mut expected = [
        named(4, "await", UNBOUND_WAIT),
        named(5, "await", UNBOUND_WAIT),
        named(9, "_ =", SWALLOWED),
        named(10, "drop", SWALLOWED),
        named(11, "drop", SWALLOWED),
        named(13, "_ =>", SWALLOWED),
        named(14, "unwrap_or_else", SWALLOWED),
        named(15, "Err(_)", SWALLOWED),
        named(16, "send", UNBOUND_WAIT),
        named(17, "status", UNBOUND_WAIT),
    ];
    expected.sort();
    assert_eq!(found, expected);
}

#[test]
fn a_verb_that_ends_something_fails_where_one_of_its_definitions_does_and_another_name_where_all_do() {
    let text = "impl Pool {
    fn close(&self) -> Result<(), Failure> { Ok(()) }
    fn sweep(&self) -> Result<(), Failure> { Ok(()) }
}
impl Markup {
    fn close(&self) {}
    fn sweep(&self) {}
}
fn g(pool: &Pool) {
    let closed = pool.close();
    drop(closed);
    let swept = pool.sweep();
    drop(swept);
}";
    let sources = [source("crates/one/src/a.rs", text)];
    let trees = xtask::syntax::parse(&sources);
    let said = format!("crates/one/src/a.rs:10: g: drop: {SWALLOWED}, {OR_LISTED}");
    assert_eq!(hazards::faults(&trees.parsed, &[]), [said]);
}

#[test]
fn a_receiver_under_another_name_is_a_receiver_still() {
    let text = "type InputPieces = Receiver<io::Result<Vec<u8>>>;
type Kept = InputPieces;
fn f(pieces: InputPieces, more: Kept, plain: Vec<u8>) {
    for piece in pieces {}
    for byte in plain {}
    for piece in more {}
}";
    let sources = [source("crates/one/src/a.rs", text)];
    let trees = xtask::syntax::parse(&sources);
    let named = |line: usize| format!("crates/one/src/a.rs:{line}: f: for: {UNBOUND_WAIT}, {OR_LISTED}");
    assert_eq!(hazards::faults(&trees.parsed, &[]), [named(4), named(6)]);
}
