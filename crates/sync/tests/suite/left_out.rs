use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use sift_sync::naming::WORKER_ENDED;
use sift_sync::numberless::MOST_NUMBERLESS;
use sift_sync::pass::Stopped;
use sift_testkit::encoder::{Manner, times};
use sift_testkit::kit::Kit;
use sift_testkit::seeded::Seeded;

use crate::faltering::{Falter, Faltering, Judging, ended, word};
use crate::numberless::blank_rows;
use crate::retrials::{fake, synced};
use crate::support::{put, rows, tag, vectors};

type Tested = Result<(), Box<dyn std::error::Error>>;

const SOUND: usize = 60;
const SEEDS: u64 = 6;
const MOST_ENDING: u64 = 5;

struct EndingModel {
    model: Arc<Faltering>,
    ends: Arc<AtomicUsize>,
}

fn ending(number: usize) -> String {
    format!("poison harbour {} amber", tag(number))
}

fn put_ending(kit: &Kit, count: usize, drawn: &mut Seeded) {
    for number in 0..count {
        let among = drawn.below(u64::try_from(SOUND).unwrap_or(u64::MAX));
        kit.tree.put(&format!("docs/d{among:03}e{number:03}.txt"), &ending(number));
    }
}

fn ending_on_poison() -> Result<EndingModel, Box<dyn std::error::Error>> {
    ending_on("poison")
}

fn ending_on(marked: &str) -> Result<EndingModel, Box<dyn std::error::Error>> {
    let whole = fake(Manner::default());
    let poison = word(&whole, marked)?;
    let ends = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&ends);
    let judging: Judging = Box::new(move |_, sent| {
        if !sent.iter().any(|row| row.contains(&poison)) {
            return Falter::Sound;
        }
        counted.fetch_add(1, Ordering::SeqCst);
        Falter::Unanswered(ended())
    });
    Ok(EndingModel { model: Faltering::over(whole, judging), ends })
}

#[test]
fn whatever_the_folder_each_passage_that_ends_the_worker_is_left_out_and_every_other_is_encoded_once() -> Tested {
    for seed in 0..SEEDS {
        let mut drawn = Seeded::new(seed);
        let ending_ones = usize::try_from(drawn.below(MOST_ENDING).saturating_add(1))?;
        let kit = Kit::new()?;
        put(&kit, 0, SOUND);
        put_ending(&kit, ending_ones, &mut drawn);
        let EndingModel { model, ends } = ending_on_poison()?;
        let report = synced(&kit, &model)?;
        let left_out = u64::try_from(ending_ones)?;
        assert_eq!((report.meaning.as_deref(), report.numberless), (None, left_out), "seed {seed}");
        assert_eq!(vectors(&kit), rows(&kit), "seed {seed}");
        for number in 0..SOUND {
            let text = format!("ferry {} cargo", tag(number));
            assert_eq!(times(&model.inner, &text)?, 1, "seed {seed}: {text}");
        }
        for number in 0..ending_ones {
            assert_eq!(times(&model.inner, &ending(number))?, 0, "seed {seed}: ending passage {number}");
        }
        let before = ends.load(Ordering::SeqCst);
        let again = synced(&kit, &model)?;
        let asked = ends.load(Ordering::SeqCst).saturating_sub(before);
        assert_eq!((again.meaning, again.restarts, again.numberless), (None, left_out, left_out), "seed {seed}");
        assert_eq!((asked, vectors(&kit)), (ending_ones, rows(&kit)), "seed {seed}: each is asked once more, alone");
        for number in 0..SOUND {
            let text = format!("ferry {} cargo", tag(number));
            assert_eq!(times(&model.inner, &text)?, 1, "seed {seed}: {text} after the second sync");
        }
    }
    Ok(())
}

#[test]
fn more_passages_that_end_the_worker_than_a_sync_may_leave_out_end_the_sync() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, SOUND);
    put_ending(&kit, MOST_NUMBERLESS.saturating_add(1), &mut Seeded::new(1));
    let report = synced(&kit, &ending_on_poison()?.model)?;
    assert_eq!(report.meaning, Some(Stopped::Numberless.to_string()));
    Ok(())
}

fn held_files(kit: &Kit) -> Vec<String> {
    kit.collection.snapshot().manifest().names()
}

#[test]
fn a_passage_left_out_is_sent_again_by_the_next_sync_alone_and_nothing_else_is_encoded_again() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, SOUND);
    put_ending(&kit, 1, &mut Seeded::new(3));
    assert_eq!(synced(&kit, &ending_on_poison()?.model)?.numberless, 1);
    let mended = Faltering::over(fake(Manner::default()), Box::new(|_, _| Falter::Sound));
    let again = synced(&kit, &mended)?;
    assert_eq!((again.meaning, again.numberless), (None, 0));
    assert_eq!((times(&mended.inner, &ending(0))?, mended.log.sent().len()), (1, 1));
    assert_eq!((vectors(&kit), blank_rows(&kit)?), (rows(&kit), 0));
    let settled = synced(&kit, &mended)?;
    assert_eq!((settled.meaning, settled.encoded, mended.log.sent().len()), (None, 0, 1));
    Ok(())
}

#[test]
fn a_passage_that_fails_again_is_told_with_its_reason_and_no_file_of_the_store_changes() -> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, SOUND);
    put_ending(&kit, 1, &mut Seeded::new(3));
    let EndingModel { model, ends } = ending_on_poison()?;
    assert_eq!(synced(&kit, &model)?.numberless, 1);
    let (files, before) = (held_files(&kit), ends.load(Ordering::SeqCst));
    let again = synced(&kit, &model)?;
    let named: Vec<&str> = again.numberless_files.iter().map(|file| file.reason.as_str()).collect();
    assert_eq!((again.meaning, again.numberless, named), (None, 1, vec![WORKER_ENDED]));
    assert_eq!((again.encoded, again.restarts, ends.load(Ordering::SeqCst).saturating_sub(before)), (0, 1, 1));
    assert_eq!((held_files(&kit), blank_rows(&kit)?), (files, 1));
    Ok(())
}

#[test]
fn of_two_passages_left_out_in_one_segment_the_one_the_model_now_takes_gets_its_vector_and_the_other_is_named_once()
-> Tested {
    let kit = Kit::new()?;
    put(&kit, 0, SOUND);
    kit.tree.put("docs/venom.txt", "venom harbour amber");
    put_ending(&kit, 1, &mut Seeded::new(3));
    let whole = fake(Manner::default());
    let marked = [word(&whole, "poison")?, word(&whole, "venom")?];
    let both = Faltering::over(
        whole,
        Box::new(move |_, sent| {
            let ends = sent.iter().any(|row| marked.iter().any(|id| row.contains(id)));
            if ends { Falter::Unanswered(ended()) } else { Falter::Sound }
        }),
    );
    assert_eq!(synced(&kit, &both)?.numberless, 2);
    let EndingModel { model, .. } = ending_on_poison()?;
    let again = synced(&kit, &model)?;
    assert_eq!((again.meaning, again.numberless, again.numberless_files.len()), (None, 1, 1));
    assert_eq!((vectors(&kit), blank_rows(&kit)?), (rows(&kit), 1));
    assert_eq!(times(&model.inner, "venom harbour amber")?, 1);
    Ok(())
}
