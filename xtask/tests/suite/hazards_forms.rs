use xtask::hazards::{SWALLOWED, UNBOUND_WAIT};

use crate::hazards::{named, told};

#[test]
fn a_handle_awaited_where_it_is_made_or_borrowed_is_a_wait_unless_a_timeout_holds_it() {
    let text = "async fn f(runtime: &Runtime, mut running: JoinHandle<u8>, mut set: JoinSet<u8>) {
    let one = tokio::task::spawn_blocking(work).await;
    let two = runtime.spawn(work).await;
    let three = (&mut running).await;
    let four = set.join_next().await;
    let five = timeout(MOST, tokio::task::spawn_blocking(work)).await;
    let six = plain(work).await;
    let seven = (running).await;
}";
    let awaited = [(2, "await"), (3, "await"), (4, "await"), (5, "await"), (8, "await")];
    assert_eq!(told(text), named("f", &awaited, UNBOUND_WAIT));
}

#[test]
fn a_result_dropped_under_a_name_in_a_pattern_or_after_an_await_is_named_and_one_that_is_shown_is_not() {
    let text = "type Answer = Result<u8, Failure>;
struct Log { written: u8 }
async fn f(sender: Sender<u8>, file: File, log: &mut Log) -> Answer {
    drop(sender.send(1).await);
    drop(file.sync_all().await);
    let told = stored();
    _ = told;
    let written = stored();
    drop(written);
    log.written = 1;
    let (_one, _two) = (stored(), stored());
    let shown = stored();
    note(&format!(\"{shown:?}\"));
    let kept = stored();
    note(&format!(\"{}\", kept.is_ok()));
    let (first, second) = (stored(), stored());
    first?;
    let logged = stored();
    keep!(logged: u8);
    second
}
fn stored() -> Answer { Ok(1) }";
    let lost = [(4, "drop"), (5, "drop"), (6, "drop"), (8, "drop"), (11, "let _"), (11, "let _")];
    let mut expected = [named("f", &lost, SWALLOWED), named("f", &[(4, "send")], UNBOUND_WAIT)].concat();
    expected.sort();
    let mut found = told(text);
    found.sort();
    assert_eq!(found, expected);
}

#[test]
fn a_wildcard_arm_loses_an_error_beside_any_pattern_of_success_unless_the_error_is_passed_on() {
    let text = "type Answer = Result<u8, Failure>;
fn f(read: Answer, held: &mut Lines, one: Answer, two: Answer, kind: Kind) -> Answer {
    let a = match held.next() { Some(Ok(piece)) => piece, _ => 0 };
    let b = match (one, two) { (Ok(left), Ok(right)) => left + right, _ => 0 };
    let c = match read { Ok(1) | Ok(2) => 1, _ => 0 };
    let d = match read { Ok(value) => value, _error => 0 };
    let h = match read { Ok(count) if count > 0 => Ok(count), Err(error) => Err(error), _ => Ok(0) };
    let i = match read { Ok(value) => value, _ => return Err(Failure::Gone) };
    let j = match read { Ok(value) => Ok(value), _ => Err(Failure::Gone) };
    let k = match kind { Kind::One => 1, _ => 0 };
    let l = match read { Ok(value) => value, _ => Err(Failure::Gone)? };
    h
}";
    assert_eq!(told(text), named("f", &[(3, "_ =>"), (4, "_ =>"), (5, "_ =>"), (6, "_ =>")], SWALLOWED));
}

#[test]
fn a_wait_that_a_timeout_takes_or_awaits_is_no_wait_without_a_deadline() {
    let text =
        "async fn f(taken: Receiver<u8>, listener: Listener, mut child: Child, taking: std::sync::mpsc::Receiver<u8>) {
    let a = timeout(MOST, taken.recv()).await;
    let b = timeout(MOST, listener.accept()).await;
    let c = timeout(MOST, child.wait()).await;
    let d = timeout(MOST, TcpStream::connect(address)).await;
    let e = timeout(MOST, async { taken.recv().await }).await;
    let g = timeout(MOST, wrapped(taken.recv())).await;
    for one in Receiver::iter(&taking) {}
    let h = taken.recv().await;
    let i = child.wait().await;
}";
    assert_eq!(told(text), named("f", &[(7, "recv"), (8, "iter"), (9, "recv"), (10, "wait")], UNBOUND_WAIT));
}

#[test]
fn success_under_its_full_name_is_success_still() {
    let text = "fn f(read: Result<u8, Failure>) {
    let Ok(one) = read else { return };
    let Result::Ok(two) = read else { return };
    let Some(three) = held.first() else { return };
}";
    assert_eq!(told(text), named("f", &[(2, "let Ok else"), (3, "let Ok else")], SWALLOWED));
}

#[test]
fn a_receiver_is_one_under_any_of_its_names_and_a_list_of_receivers_is_none() {
    let text = "use std::sync::mpsc::Receiver as Taking;
type Kept = InputPieces;
type InputPieces = Receiver<u8>;
fn f(kept: Kept, taken: Taking<u8>, ends: Vec<Receiver<u8>>, maybe: Option<Receiver<u8>>, boxed: Box<Receiver<u8>>) {
    for one in kept {}
    for one in taken {}
    for end in ends { drop(end); }
    for one in maybe.into_iter().flatten() {}
    for one in boxed.iter() {}
}
fn g(shared: &Receiver<u8>, plain: Vec<u8>) {
    for one in shared {}
    for one in plain {}
}";
    let within = named("f", &[(5, "for"), (6, "for"), (8, "into_iter"), (9, "iter")], UNBOUND_WAIT);
    assert_eq!(told(text), [within, named("g", &[(12, "for")], UNBOUND_WAIT)].concat());
}

#[test]
fn every_verb_that_ends_something_fails_where_one_of_its_definitions_does() {
    let written = |verb: &str| {
        format!(
            "impl Pool {{\n    fn {verb}(&self) -> Result<(), Failure> {{ Ok(()) }}\n}}\nimpl Markup {{\n    fn {verb}(&self) \
             {{}}\n}}\nfn g(pool: &Pool) {{\n    let ended = pool.{verb}();\n    drop(ended);\n}}"
        )
    };
    for verb in ["close", "discard", "finish", "leave", "publish", "seal", "settle", "stop"] {
        assert_eq!(told(&written(verb)), named("g", &[(8, "drop")], SWALLOWED), "{verb}");
    }
    assert_eq!(told(&written("sweep")), Vec::<String>::new());
}

#[test]
fn an_arm_that_hands_the_error_on_loses_nothing_and_a_guarded_one_excuses_no_other() {
    let text = "fn f(read: Result<u8, Failure>, next: Option<Result<u8, Failure>>) -> Result<u8, Failure> {
    let one = match read {
        Ok(found) => found,
        Err(_late) => return Err(Failure::Late),
    };
    let two = match next {
        Some(Ok(found)) => found,
        Some(Err(error)) => return Err(error),
        _ => 0,
    };
    let three = match read {
        Ok(found) => found,
        _ => {
            tidy();
            Err(Failure::Late)?
        }
    };
    let four = match read {
        Ok(found) => Some(found),
        Err(error) if error.absent() => None,
        _ => None,
    };
    let five = match read {
        Ok(found) => found,
        Err(_) => 0,
    };
    let six = match read {
        Ok(found) => found,
        (Err(error)) => return Err(error),
        _ => 0,
    };
    Ok(one)
}";
    assert_eq!(told(text), named("f", &[(21, "_ =>"), (25, "Err(_)")], SWALLOWED));
}

#[test]
fn an_error_inside_success_excuses_no_other_arm_and_a_block_raises_with_or_without_its_semicolon() {
    let text = "fn g(read: Result<u8, Failure>, nested: Result<Result<u8, Failure>, Lost>) -> Result<u8, Failure> {
    let one = match nested {
        Ok(Ok(found)) => found,
        Ok(Err(error)) => return Err(error),
        _ => 0,
    };
    let two = match read {
        Ok(found) => found,
        _ => {
            tidy();
            return Err(Failure::Late);
        }
    };
    let three = match read {
        Ok(found) => found,
        _ => {
            Err(Failure::Late);
        }
    };
    let four = match read {
        Ok(found) => found,
        Err(_late) => {
            tidy();
            return Err(Failure::Late);
        }
    };
    let five = match read {
        Ok(found) => found,
        _ => {
            Err(Failure::Late)?;
        }
    };
    Ok(one)
}";
    assert_eq!(told(text), named("g", &[(5, "_ =>"), (16, "_ =>")], SWALLOWED));
}

#[test]
fn a_conversion_that_failed_may_be_made_an_option_and_any_other_error_may_not() {
    let text = "fn f(text: &str, one: u64, read: Result<u8, Failure>) -> Option<u8> {
    let port = text.parse().ok();
    let typed = text.trim().parse::<u8>().ok()?;
    let small = u32::try_from(one).ok();
    let into: Option<u8> = one.try_into().ok();
    let number = parts.next()?.parse().ok()?;
    let within = found.and_then(|one| u8::try_from(one).ok());
    let lost = read.ok();
    let gone = std::fs::read_to_string(text).ok();
    let sent = file.flush().ok();
    let later = std::fs::read_to_string(text).and_then(|text| text.parse()).ok();
    let written = text.parse().and_then(|one| keep(one)).ok();
    first(port, small, into)
}";
    let lost = [(8, "ok"), (9, "ok"), (10, "ok"), (11, "ok"), (12, "ok")];
    assert_eq!(told(text), named("f", &lost, SWALLOWED));
}

#[test]
fn an_arm_for_one_kind_of_error_excuses_no_arm_that_loses_the_others() {
    let text = "fn f(got: Result<u8, RecvTimeoutError>, next: Option<Result<u8, Failure>>) -> Result<u8, Failure> {
    let one = match got {
        Ok(found) => found,
        Err(Timeout) => return Err(Failure::Late),
        _ => 0,
    };
    let two = match next {
        Some(Ok(found)) => found,
        Some(Err(GONE)) => return Err(Failure::Late),
        _ => 0,
    };
    let three = match got {
        Ok(found) => found,
        Err(late) => return Err(late.into()),
        _ => 0,
    };
    let four = match got {
        Ok(found) => found,
        Err(Timeout) => 0,
        Err(Disconnected) => return Err(Failure::Gone),
    };
    let five = match got {
        Ok(found) => found,
        Err(Timeout) => 0,
        _ => return Err(Failure::Gone),
    };
    Ok(one)
}";
    assert_eq!(told(text), named("f", &[(5, "_ =>"), (10, "_ =>")], SWALLOWED));
}

#[test]
fn a_conversion_made_an_option_that_nobody_uses_is_a_lost_error_and_one_that_is_used_is_not() {
    let text = "fn f(text: &str, one: u64, ports: &mut Vec<u16>, last: &mut Option<u16>) -> Option<u16> {
    text.parse::<u16>().ok();
    (u16::try_from(one).ok());
    let _ = text.parse::<u16>().ok();
    let _: Option<u16> = one.try_into().ok();
    _ = text.parse::<u16>().ok();
    let _unread = text.parse::<u16>().ok();
    let dropped = text.parse::<u16>().ok();
    drop(dropped);
    drop(text.parse::<u16>().ok());
    ports.iter().for_each(|_| {
        text.parse::<u16>().ok();
    });
    let bound = text.parse::<u16>().ok();
    ports.extend(text.parse::<u16>().ok());
    ports.extend(bound);
    text.parse().ok().map(|port| ports.push(port));
    *last = text.parse().ok();
    if text.is_empty() {
        return text.parse().ok();
    }
    keep(text.parse::<u16>().ok());
    let read = |text: &str| text.parse::<u16>().ok();
    read(text);
    text.parse().ok()
}";
    let lost = [(2, "ok"), (3, "ok"), (4, "ok"), (5, "ok"), (6, "ok"), (7, "ok"), (8, "ok"), (10, "drop"), (12, "ok")];
    let mut found = told(text);
    found.sort_by_key(|fault| fault.split(':').nth(1).and_then(|row| row.parse::<usize>().ok()));
    assert_eq!(found, named("f", &lost, SWALLOWED));
}

#[test]
fn an_associated_function_named_as_a_value_is_judged_by_its_type_and_name_together() {
    let text = "fn f(rows: Vec<Vec<u8>>) {
    let flat = rows.into_iter().flat_map(Vec::into_iter);
    let sizes = flat.map(Receiver::len);
}";
    assert_eq!(told(text), Vec::<String>::new());
}

#[test]
fn an_import_named_after_the_first_part_of_its_own_path_is_followed_once() {
    let text = "use std::thread as std;
fn f() { std::park(); }";
    assert_eq!(told(text), named("f", &[(2, "park")], UNBOUND_WAIT));
}

#[test]
fn a_receiver_declared_inside_a_macro_is_one_and_a_type_of_another_name_is_none() {
    let text = "fn f(count: Span) {
    run!(|taken: Receiver<u8>| { for one in taken {} });
    for one in count {}
}";
    assert_eq!(told(text), named("f", &[(2, "for")], UNBOUND_WAIT));
}

#[test]
fn a_result_dropped_inside_a_macro_is_dropped() {
    let text = "fn f() {
    let kept = stored();
    held!(drop(kept));
}
fn stored() -> Result<u8, Failure> { Ok(1) }";
    assert_eq!(told(text), named("f", &[(2, "drop")], SWALLOWED));
}
