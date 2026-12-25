use std::sync::mpsc;
use std::time::Duration;

use sift_encode::{CROWDED, Encoder, MOST_BATCHES, MOST_PENDING, Running, Urgency};
use sift_proto::message::{CALLS_AHEAD, Message};

use crate::scripted::{answer, shot};
use crate::{PATIENCE, Talk, Tested, finished, greeting_then, joined, opened, package_at, ready, said};

#[test]
fn calls_past_the_queue_bound_are_refused_and_a_call_given_up_before_it_was_sent_is_never_sent() -> Tested {
    let (_folder, package) = opened(None)?;
    let (tell, heard) = mpsc::channel::<()>();
    let (go, told) = mpsc::channel::<()>();
    let (address, server) = greeting_then(ready(&package), move |mut talk| {
        let mut shots = Vec::new();
        for _ in 0..CALLS_AHEAD {
            shots.push(shot(&mut talk)?);
            tell.send(()).map_err(|error| error.to_string())?;
        }
        told.recv().map_err(|error| error.to_string())?;
        shots.iter().try_for_each(|asked| answer(&mut talk, asked))?;
        talk.drain()
    })?;
    let worker = joined(&address, &package)?;
    let mut pending = Vec::new();
    let refused = loop {
        match worker.submit(vec![vec![1]], Urgency::Bulk) {
            Ok(submitted) => pending.push(submitted),
            Err(fault) => break fault.to_string(),
        }
    };
    assert_eq!(refused, CROWDED);
    assert_eq!(pending.len(), MOST_PENDING);
    assert_eq!(worker.broken(), None);
    (0..MOST_BATCHES).try_for_each(|_| heard.recv())?;
    drop(pending);
    let search = |_| worker.submit(vec![vec![2]], Urgency::Within(PATIENCE));
    let searches = (MOST_BATCHES..CALLS_AHEAD).map(search).collect::<Result<Vec<_>, _>>()?;
    searches.iter().try_for_each(|_| heard.recv())?;
    let late = said(worker.encode(vec![vec![3]], Urgency::Within(Duration::ZERO)));
    assert_eq!(late.as_deref(), Some("the model worker did not answer within 0 ms"));
    assert_eq!(worker.broken(), None);
    go.send(())?;
    for submitted in searches {
        submitted.finish()?;
    }
    drop(worker);
    let rows: Vec<_> = finished(server)?.iter().filter_map(asked_row).collect();
    assert_eq!(rows, [1, 1, 2, 2, 2, 2, 2, 2]);
    Ok(())
}

fn asked_row(message: &Message) -> Option<u32> {
    let Message::Encode { rows, .. } = message else { return None };
    rows.first()?.first().copied()
}

#[test]
fn calls_past_what_a_worker_holds_wait_here_where_they_can_still_be_withdrawn() -> Tested {
    let (_folder, package) = opened(None)?;
    let (tell, heard) = mpsc::channel::<()>();
    let (go, told) = mpsc::channel::<()>();
    let (address, server) = greeting_then(ready(&package), move |mut talk| {
        let shots = (0..CALLS_AHEAD).map(|_| shot(&mut talk)).collect::<Result<Vec<_>, _>>()?;
        tell.send(()).map_err(|error| error.to_string())?;
        told.recv().map_err(|error| error.to_string())?;
        shots.iter().try_for_each(|asked| answer(&mut talk, asked))?;
        let waiting = shot(&mut talk)?;
        answer(&mut talk, &waiting)?;
        talk.drain()
    })?;
    let worker = joined(&address, &package)?;
    let ask = |row: u32| worker.submit(vec![vec![row]], Urgency::Within(PATIENCE));
    let sent = (0..u32::try_from(CALLS_AHEAD)?).map(ask).collect::<Result<Vec<_>, _>>()?;
    heard.recv()?;
    let batch = worker.submit(vec![vec![40]], Urgency::Bulk)?;
    let (withdrawn, waiting) = (ask(20)?, ask(30)?);
    assert!(!batch.arrived(Duration::ZERO));
    drop((batch, withdrawn));
    go.send(())?;
    for submitted in sent {
        submitted.finish()?;
    }
    waiting.finish()?;
    assert_eq!(worker.broken(), None);
    drop(worker);
    let rows: Vec<_> = finished(server)?.iter().filter_map(asked_row).collect();
    assert_eq!(rows, [0, 1, 2, 3, 4, 5, 6, 7, 30]);
    Ok(())
}

#[test]
fn searches_that_wait_crowd_no_batch_out_and_batches_no_search() -> Tested {
    let (_folder, package) = opened(None)?;
    let (tell, heard) = mpsc::channel::<()>();
    let (address, server) = greeting_then(ready(&package), move |mut talk| {
        for _ in 0..CALLS_AHEAD {
            shot(&mut talk)?;
            tell.send(()).map_err(|error| error.to_string())?;
        }
        talk.drain()
    })?;
    let worker = joined(&address, &package)?;
    let soon = Urgency::Within(PATIENCE);
    let searches = (0..MOST_PENDING).map(|_| worker.submit(vec![vec![1]], soon)).collect::<Result<Vec<_>, _>>()?;
    (0..CALLS_AHEAD).try_for_each(|_| heard.recv_timeout(PATIENCE))?;
    assert_eq!(said(worker.submit(vec![vec![1]], soon)).as_deref(), Some(CROWDED));
    let batches =
        (0..MOST_PENDING).map(|_| worker.submit(vec![vec![2]], Urgency::Bulk)).collect::<Result<Vec<_>, _>>()?;
    assert_eq!(said(worker.submit(vec![vec![2]], Urgency::Bulk)).as_deref(), Some(CROWDED));
    assert_eq!(said(worker.submit(vec![vec![1]], soon)).as_deref(), Some(CROWDED));
    assert_eq!(worker.broken(), None);
    drop(searches);
    let again = worker.submit(vec![vec![1]], soon)?;
    assert_eq!(said(worker.submit(vec![vec![2]], Urgency::Bulk)).as_deref(), Some(CROWDED));
    drop(batches);
    drop(again);
    drop(worker);
    let rows: Vec<_> = finished(server)?.iter().filter_map(asked_row).collect();
    assert_eq!(rows, [1; CALLS_AHEAD]);
    Ok(())
}

#[test]
fn a_call_with_less_than_a_millisecond_left_is_still_urgent_and_given_one() -> Tested {
    let (_folder, package) = opened(None)?;
    let (tell, heard) = mpsc::channel();
    let (address, server) = greeting_then(ready(&package), move |mut talk| {
        while let Some(message) = talk.hear()? {
            if let Message::Encode { call, .. } = &message {
                tell.send((call.urgent, call.budget_ms)).map_err(|error| error.to_string())?;
            }
            if matches!(message, Message::Bye) {
                break;
            }
        }
        Ok(talk.seen)
    })?;
    let worker = joined(&address, &package)?;
    let asked = worker.submit(vec![vec![1]], Urgency::Within(Duration::from_micros(500)))?;
    assert_eq!(heard.recv_timeout(PATIENCE)?, (true, 1));
    drop(asked);
    drop(worker);
    finished(server)?;
    Ok(())
}

#[test]
fn a_text_longer_than_the_engines_take_is_cut_at_4096_tokens_though_its_recipe_allows_8192() -> Tested {
    let folder = tempfile::tempdir()?;
    let package = package_at(&sift_testkit::tiny::packaged_long(folder.path(), 8192)?)?;
    let (address, server) = greeting_then(ready(&package), Talk::drain)?;
    let worker = joined(&address, &package)?;
    let long = "cedar ".repeat(5000);
    assert_eq!((package.formula().most_tokens, worker.tokens(&long, false)?.len()), (8192, 4096));
    drop(worker);
    finished(server)?;
    Ok(())
}
