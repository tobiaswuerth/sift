use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::Encoder;
use sift_index::scan::covered;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_sync::encode::MEANING_STAGES;
use sift_sync::source::Source;
use sift_sync::{Heard, Plan, WORD_STAGES, watched};
use sift_testkit::clock::until;
use sift_testkit::encoder::{Fake, Fed, Manner, at_hand};
use sift_testkit::kit::Kit;
use sift_testkit::meaning::encode;
use sift_testkit::seeded::Seeded;
use sift_testkit::tree::Tree;

use crate::rig::Rig;
use crate::support::{plan, sized, tag};

const EVERY: Duration = Duration::from_millis(20);

type Tested = Result<(), Box<dyn std::error::Error>>;

fn put(kit: &Kit, from: usize, docs: usize) {
    let mut seeded = Seeded::new(4);
    for number in (from..).take(docs) {
        kit.tree.put(&format!("docs/d{number}.txt"), &format!("doc{number} {}", seeded.words(59)));
    }
}

fn pair(fake: Fake) -> (Arc<Fake>, Arc<dyn Encoder>) {
    let fake = Arc::new(fake);
    let encoder: Arc<dyn Encoder> = Arc::<Fake>::clone(&fake);
    (fake, encoder)
}

fn synced(docs: usize) -> Result<(Kit, u64), Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    put(&kit, 0, docs);
    let passages = kit.sync()?.passages;
    Ok((kit, passages))
}

fn held(kit: &Kit) -> (u64, u64) {
    let snapshot = kit.collection.snapshot();
    let (mut vectors, mut rows) = (0_u64, 0_u64);
    for part in snapshot.parts() {
        let mut next = 0;
        for attached in &part.vectors {
            assert_eq!(attached.first(), next, "vectors leave a gap");
            next = next.saturating_add(attached.rows());
        }
        assert_eq!(covered(&part.vectors), next);
        vectors = vectors.saturating_add(u64::from(next));
        rows = rows.saturating_add(u64::from(part.opened.rows.count()));
    }
    (vectors, rows)
}

#[test]
fn every_passage_gets_a_vector_and_the_stages_report_what_they_handled() -> Tested {
    let (kit, passages) = synced(10)?;
    let (fake, encoder) = pair(Fake::new("one"));
    let report = encode(&kit, &encoder, EVERY)?;
    assert_eq!((report.encoded, report.meaning.clone()), (passages, None));
    assert_eq!(fake.encoded().rows, passages);
    assert_eq!(held(&kit), (passages, passages));
    assert!(passages > 3, "several segments are needed");
    assert_eq!(kit.collection.snapshot().manifest().encoder, Some(Fake::key("one")));
    let encoding = report.stages.iter().filter(|stage| MEANING_STAGES.contains(&stage.name));
    let stages: Vec<(&str, u64)> = encoding.map(|stage| (stage.name, stage.tally.units)).collect();
    let segments = u64::try_from(kit.collection.snapshot().parts().len())?;
    assert_eq!(stages, [("passages", segments), ("tokenize", segments), ("encode", passages)]);
    Ok(())
}

#[test]
fn a_batch_never_holds_more_rows_than_one_model_call_takes() -> Tested {
    let (kit, passages) = synced(100)?;
    let (fake, encoder) = pair(Fake::new("one"));
    encode(&kit, &encoder, EVERY)?;
    assert_eq!(fake.encoded().rows, passages);
    let widest = fake.widest();
    assert!(widest > 0 && widest <= 64, "a call held {widest} rows");
    Ok(())
}

#[test]
fn a_second_run_encodes_nothing_and_a_later_sync_adds_only_its_new_rows() -> Tested {
    let (kit, passages) = synced(6)?;
    let (fake, encoder) = pair(Fake::new("one"));
    encode(&kit, &encoder, EVERY)?;
    let number = kit.collection.snapshot().manifest().number;
    let again = encode(&kit, &encoder, EVERY)?;
    assert_eq!((again.encoded, again.meaning), (0, None));
    assert_eq!((fake.encoded().rows, kit.collection.snapshot().manifest().number), (passages, number));

    put(&kit, 6, 4);
    let added = kit.sync()?.passages;
    assert!(added > 0);
    assert_eq!(held(&kit), (passages, passages + added));
    let more = encode(&kit, &encoder, EVERY)?;
    assert_eq!((more.encoded, fake.encoded().rows), (added, passages + added));
    assert_eq!(held(&kit), (passages + added, passages + added));
    Ok(())
}

#[test]
fn an_encoder_of_another_model_is_refused_and_leaves_the_vectors_alone() -> Tested {
    let (kit, passages) = synced(4)?;
    let (_, first) = pair(Fake::new("one"));
    encode(&kit, &first, EVERY)?;
    let (other, second) = pair(Fake::new("two"));
    let refused = encode(&kit, &second, EVERY)?;
    assert!(refused.meaning.as_ref().is_some_and(|reason| reason.contains("another model")), "{refused:?}");
    assert_eq!((other.encoded().rows, held(&kit)), (0, (passages, passages)));
    assert_eq!(kit.collection.snapshot().manifest().encoder, Some(Fake::key("one")));
    Ok(())
}

#[test]
fn a_tokenizer_that_fails_ends_the_run_and_a_later_run_finishes_the_rest() -> Tested {
    let (kit, passages) = synced(12)?;
    kit.tree.put("docs/poison.txt", &format!("poison {}", Seeded::new(9).words(59)));
    let total = passages + kit.sync()?.passages;
    let (_, broken) = pair(Fake::with("one", Manner { refused: Some("poison".to_owned()), ..Manner::default() }));
    let first = encode(&kit, &broken, EVERY)?;
    assert!(first.meaning.as_ref().is_some_and(|reason| reason.contains("poison")), "{:?}", first.meaning);
    let (vectors, rows) = held(&kit);
    assert_eq!((vectors, first.encoded < total, rows), (first.encoded, true, total));
    let (_, working) = pair(Fake::new("one"));
    let second = encode(&kit, &working, EVERY)?;
    assert_eq!((second.meaning, first.encoded + second.encoded), (None, total));
    assert_eq!(held(&kit), (total, total));
    Ok(())
}

#[test]
fn an_encoder_that_fails_after_some_batches_keeps_what_was_whole() -> Tested {
    let (kit, total) = synced(400)?;
    let (_, failing) = pair(Fake::with("one", Manner { failing_from: Some(1), ..Manner::default() }));
    let first = encode(&kit, &failing, EVERY)?;
    assert!(first.meaning.as_ref().is_some_and(|reason| reason.contains("told to fail")), "{:?}", first.meaning);
    let (vectors, rows) = held(&kit);
    assert_eq!((vectors, first.encoded < total, rows), (first.encoded, true, total));
    let (_, working) = pair(Fake::new("one"));
    let second = encode(&kit, &working, EVERY)?;
    assert_eq!((second.meaning, first.encoded + second.encoded), (None, total));
    assert_eq!(held(&kit), (total, total));
    Ok(())
}

#[test]
fn an_encoder_that_fails_at_once_attaches_nothing() -> Tested {
    let (kit, total) = synced(5)?;
    let number = kit.collection.snapshot().manifest().number;
    let (_, failing) = pair(Fake::with("one", Manner { failing_from: Some(0), ..Manner::default() }));
    let run = encode(&kit, &failing, EVERY)?;
    assert_eq!(run.meaning.as_deref(), Some("the fake encoder was told to fail, at call 0"));
    assert_eq!((run.encoded, held(&kit)), (0, (0, total)));
    let manifest = kit.collection.snapshot().manifest().clone();
    assert_eq!((manifest.number, manifest.encoder), (number, None));
    Ok(())
}

#[test]
fn parts_are_published_while_the_run_is_still_going() -> Tested {
    let (kit, total) = synced(400)?;
    let (fake, encoder) = pair(Fake::with("one", Manner { pausing_at: Some(1), ..Manner::default() }));
    let report = std::thread::scope(|scope| -> Result<_, Failure> {
        let running = scope.spawn(|| encode(&kit, &encoder, EVERY));
        until(|| kit.collection.snapshot().parts().iter().any(|part| !part.vectors.is_empty()));
        let (midway, _) = held(&kit);
        fake.resume();
        let done = running.join().unwrap_or_else(|_| Err(Failure::Late(std::path::PathBuf::from("run"))));
        assert!(midway > 0 && midway < total, "the vectors were not partly published: {midway} of {total}");
        done
    })?;
    assert_eq!((report.encoded, report.meaning, held(&kit)), (total, None, (total, total)));
    Ok(())
}

#[test]
fn a_store_file_lost_after_the_words_sync_is_given_up_and_what_it_held_is_encoded_too() -> Tested {
    let (kit, total) = synced(6)?;
    let id = kit.collection.snapshot().manifest().segments.first().map(|segment| segment.id).ok_or("a segment")?;
    kit.files.remove(&std::path::Path::new("store").join(format!("seg/{id}.text")))?;
    let (_, encoder) = pair(Fake::new("one"));
    let run = encode(&kit, &encoder, EVERY)?;
    assert_eq!((run.meaning, run.encoded, held(&kit)), (None, total, (total, total)));
    assert_eq!(kit.collection.snapshot().damaged(), []);
    Ok(())
}

#[test]
fn a_store_that_cannot_be_written_fails_the_run_itself() -> Tested {
    let (kit, _) = synced(4)?;
    let (_, encoder) = pair(Fake::new("one"));
    kit.files.faults.crash_at(kit.files.faults.changes());
    let crashed = encode(&kit, &encoder, EVERY).err().map(|failure| failure.to_string());
    assert!(crashed.is_some_and(|reason| reason.ends_with("the process crashed")));
    Ok(())
}

#[test]
fn an_encoder_that_answers_with_fewer_vectors_than_rows_fails_the_run() -> Tested {
    let (kit, total) = synced(4)?;
    let (_, mute) = pair(Fake::with("one", Manner { mute: true, ..Manner::default() }));
    let run = encode(&kit, &mute, EVERY)?;
    assert_eq!(
        run.meaning.as_deref(),
        Some(
            "the model answered with vectors that are missing, of another width, not numbers or not of length one: check the model folder, then sync again"
        )
    );
    assert_eq!((run.encoded, held(&kit)), (0, (0, total)));
    Ok(())
}

#[test]
fn a_failing_tokenizer_ends_the_run_without_waiting_for_the_publish_interval() -> Tested {
    let (kit, _) = synced(6)?;
    let (_, broken) = pair(Fake::with("one", Manner { refused: Some("doc2".to_owned()), ..Manner::default() }));
    let run = encode(&kit, &broken, Duration::from_secs(60))?;
    assert_eq!(run.meaning.as_deref(), Some("the fake tokenizer was told to refuse `doc2`"));
    Ok(())
}

#[test]
fn a_failing_encoder_ends_the_run_without_waiting_for_the_publish_interval() -> Tested {
    let (kit, _) = synced(6)?;
    let (_, failing) = pair(Fake::with("one", Manner { failing_from: Some(0), ..Manner::default() }));
    let run = encode(&kit, &failing, Duration::from_secs(60))?;
    assert_eq!(run.meaning.as_deref(), Some("the fake encoder was told to fail, at call 0"));
    Ok(())
}

#[test]
fn a_tokenizer_that_unwinds_fails_the_sync_with_why_and_a_later_sync_finishes_the_rest() -> Tested {
    let (kit, passages) = synced(12)?;
    kit.tree.put("docs/poison.txt", &format!("poison {}", Seeded::new(9).words(59)));
    let total = passages + kit.sync()?.passages;
    let (_, broken) = pair(Fake::with("one", Manner { unwound: Some("poison".to_owned()), ..Manner::default() }));
    let reason = "the sync stopped on an internal error: the fake tokenizer broke on `poison`";
    let ended = encode(&kit, &broken, EVERY).err().map(|failure| failure.to_string());
    assert!(ended.as_ref().is_some_and(|why| why.ends_with(reason)), "{ended:?}");
    let (kept, rows) = held(&kit);
    assert!(kept < total && rows == total, "{kept} of {rows}");
    let (_, working) = pair(Fake::new("one"));
    let second = encode(&kit, &working, EVERY)?;
    assert_eq!((second.meaning, kept + second.encoded, held(&kit)), (None, total, (total, total)));
    Ok(())
}

#[test]
fn passages_cut_inside_one_long_line_are_encoded_from_their_own_words_alone() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("docs/long.txt", &Seeded::new(17).words(1_000));
    let passages = kit.sync()?.passages;
    assert!(passages > 1, "one line of a thousand words is cut into several passages, not {passages}");
    let (fake, encoder) = pair(Fake::new("m"));
    encode(&kit, &encoder, EVERY)?;
    assert_eq!(fake.encoded(), Fed { rows: passages, tokens: 1_000 }, "each word of the line reaches the model once");
    Ok(())
}

#[test]
fn the_stages_are_told_as_the_pass_begins_and_while_it_runs() -> Tested {
    let (kit, _) = synced(6)?;
    let (fake, encoder) = pair(Fake::with("m", Manner { pausing_at: Some(0), ..Manner::default() }));
    let reports: Mutex<Vec<Vec<&'static str>>> = Mutex::new(Vec::new());
    let hear = |heard: Heard| {
        if let Heard::Stages(stages) = heard {
            locked(&reports).push(stages.iter().map(|stage| stage.name).collect());
        }
    };
    let asked = Plan { encoder: Some(at_hand(encoder)), ..plan(3, EVERY) };
    let source: Arc<dyn Source> = Arc::<Tree>::clone(&kit.tree);
    let done = std::thread::scope(|scope| {
        let pass = scope.spawn(|| watched(&kit.pool, &kit.collection, source, asked, &hear));
        until(|| locked(&reports).len() >= 2);
        fake.resume();
        pass.join()
    });
    done.unwrap_or_else(|panic| std::panic::resume_unwind(panic))?;
    let reports = locked(&reports);
    assert!(reports.len() >= 2, "{reports:?}");
    let stages: Vec<&str> = WORD_STAGES.into_iter().chain(MEANING_STAGES).collect();
    assert!(reports.iter().all(|names| *names == stages), "{reports:?}");
    Ok(())
}

#[test]
fn a_changed_document_reuses_the_vectors_of_its_unchanged_passages() -> Tested {
    let kit = Kit::new()?;
    let note = Seeded::new(11).note(4);
    kit.tree.put("docs/note.md", &note);
    crate::support::put(&kit, 0, 20);
    let first = sized(&kit, 100)?.passages;
    let (fake, encoder) = pair(Fake::new("m"));
    encode(&kit, &encoder, EVERY)?;
    assert_eq!(fake.encoded().rows, first);
    kit.tree.put("docs/note.md", &format!("{note}\n\nA closing remark about the harbor.\n"));
    let second = sized(&kit, 100)?.passages;
    assert!(second > 0, "the changed note is indexed again");
    let again = encode(&kit, &encoder, EVERY)?;
    assert!(again.encoded >= second, "{} of {second}", again.encoded);
    assert!(fake.encoded().rows < first.saturating_add(second), "the unchanged passages kept their vectors");
    assert_eq!(held(&kit).0, held(&kit).1);
    Ok(())
}

#[test]
fn an_encoding_into_a_store_whose_vectors_have_another_width_is_refused_and_adds_nothing() -> Tested {
    let rig = Rig::new()?;
    let texts: Vec<String> = (0..16).map(|number| format!("ferry {}", tag(number))).collect();
    let id = rig.craft(&texts)?;
    rig.attach(id, 0, 1)?;
    let (_, encoder) = pair(Fake::new("m"));
    let refused = rig.encoded(&encoder)?;
    let reason = "its vectors keep 8 dimensions and 128 are asked: remove the collection and add it anew with the \
                  dimensions it shall keep";
    let expected = Failure::Refused { path: rig.collection.folder().to_owned(), reason: reason.to_owned() };
    assert_eq!((refused.meaning, refused.encoded), (Some(expected.to_string()), 0));
    let snapshot = rig.collection.snapshot();
    let rows: u32 = snapshot.parts().iter().flat_map(|part| part.vectors.iter()).map(|file| file.rows()).sum();
    assert_eq!(rows, 1);
    Ok(())
}

#[test]
fn an_encoding_thread_that_breaks_beside_a_broken_stage_is_ended_with_the_run() -> Tested {
    let (kit, passages) = synced(4)?;
    kit.tree.put("docs/poison.txt", &format!("poison {}", Seeded::new(9).words(59)));
    let total = passages + kit.sync()?.passages;
    let (_, broken) = pair(Fake::with(
        "one",
        Manner { unwound: Some("poison".to_owned()), unwinding_from: Some(0), ..Manner::default() },
    ));
    let ended = encode(&kit, &broken, EVERY);
    let said = ended.map_or_else(|failure| failure.to_string(), |report| report.meaning.unwrap_or_default());
    let whys = ["the fake tokenizer broke on `poison`", "the fake encoder broke at call 0"];
    assert!(whys.iter().any(|why| said.ends_with(why)), "{said}");
    assert!(held(&kit).0 < total);
    Ok(())
}

#[test]
fn an_encoding_thread_that_breaks_ends_the_run_with_why() -> Tested {
    let (kit, _) = synced(4)?;
    let (_, broken) = pair(Fake::with("one", Manner { unwinding_from: Some(0), ..Manner::default() }));
    let run = encode(&kit, &broken, EVERY)?;
    let reason = "the encoding stopped on an internal error: the work broke off: the fake encoder broke at call 0";
    assert_eq!(run.meaning.as_deref(), Some(reason));
    assert_eq!(run.encoded, 0);
    Ok(())
}
