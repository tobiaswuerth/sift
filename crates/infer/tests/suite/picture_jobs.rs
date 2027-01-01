use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::page::DecoderTask;
use sift_infer::asking::{CropFitter, PictureSizing};
use sift_infer::fitting::{PixelBounds, resampled};
use sift_infer::patches::Raster;
use sift_infer::session::Breakdown;
use sift_infer::work::desk::CropJob;
use sift_infer::work::pictures::{
    PictureDone, PictureFault, PictureHands, PictureHearing, PictureJob, PictureMeans, PictureRefused,
};
use sift_proto::calls::CropAsked;
use sift_proto::page::Picture;
use sift_testkit::clock::until;
use sift_testkit::latch::Latch;
use sift_testkit::seeded::Seeded;

use crate::Tested;
use crate::decoder::crop;

const BLOCK: usize = 28;
const HANDS: usize = 3;
const PATIENCE: Duration = Duration::from_secs(8);
const FITTER: CropFitter =
    CropFitter { block: BLOCK, sizing: PictureSizing::Within(PixelBounds { least: 3_136, most: 50_176 }) };

fn seen(fitter: CropFitter, picture: &Picture) -> Option<Vec<u8>> {
    let sides = [picture.height(), picture.width()].map(|side| usize::try_from(side).unwrap_or(0));
    let [height, width] = fitter.sizing.sides(sides[0], sides[1], fitter.block)?;
    Some(resampled(&Raster { height: sides[0], width: sides[1], pixels: picture.pixels() }, height, width))
}

#[test]
fn a_crop_that_was_fitted_ahead_is_seen_by_the_model_as_the_crop_itself() -> Tested {
    let edged = CropFitter { block: BLOCK, sizing: PictureSizing::Edged(224) };
    let mut seeded = Seeded::new(773);
    let mut fitted = 0;
    let mut every = vec![[1, 190], [5, 900], [1_400, 8], [28, 56]];
    every.extend((0..12).map(|_| [600, 300].map(|most| 1 + u32::try_from(seeded.below(most)).unwrap_or(0))));
    for (seed, sides) in (0..).zip(every) {
        let given = crop(seed, sides)?;
        for fitter in [FITTER, edged] {
            let made = fitter.fitted(given.clone())?;
            assert_eq!(seen(fitter, &made), seen(fitter, &given), "{sides:?}");
            fitted += usize::from(made != given);
        }
    }
    assert!(fitted > 20, "only {fitted} crops were fitted ahead");
    Ok(())
}

fn job(call: u64) -> Result<PictureJob, Box<dyn std::error::Error>> {
    let crop = CropAsked { task: DecoderTask::Text, picture: crop(call, [40, 20])? };
    Ok(PictureJob::Crop(CropJob { call, crop, fitter: FITTER }))
}

#[derive(Default)]
struct Bench {
    gate: Latch,
    at_once: AtomicUsize,
    most: AtomicUsize,
    done: Mutex<Vec<u64>>,
}

fn hearing(bench: &Arc<Bench>) -> PictureHearing {
    let bench = Arc::clone(bench);
    Arc::new(move |done: PictureDone| {
        let now = bench.at_once.fetch_add(1, Ordering::SeqCst).saturating_add(1);
        bench.most.fetch_max(now, Ordering::SeqCst);
        assert!(!bench.gate.closed_after(PATIENCE), "the gate stayed closed");
        bench.at_once.fetch_sub(1, Ordering::SeqCst);
        locked(&bench.done).push(done.call);
    })
}

#[test]
fn a_crop_that_cannot_be_brought_to_the_size_its_decoder_sees_is_a_fault_and_never_the_crop_as_it_was() -> Tested {
    let beyond = PixelBounds { least: 5_000_000, most: 6_000_000 };
    let fitter = CropFitter { block: BLOCK, sizing: PictureSizing::Within(beyond) };
    let crop = CropAsked { task: DecoderTask::Text, picture: crop(1, [40, 20])? };
    let Err(fault) = (CropJob { call: 1, crop, fitter }).done() else { return Err("the crop was passed on".into()) };
    assert!(matches!(fault, Breakdown::Picture { width, height } if width * height >= 5_000_000), "{fault:?}");
    Ok(())
}

#[test]
fn as_many_pictures_as_there_are_hands_are_prepared_at_once_and_the_next_as_one_lands() -> Tested {
    let bench = Arc::new(Bench::default());
    let mut hands = PictureHands::new(HANDS, PictureMeans::threads(), hearing(&bench));
    for call in 1..=8 {
        hands.begin(7, job(call)?)?;
    }
    until(|| bench.at_once.load(Ordering::SeqCst) == HANDS);
    bench.gate.release();
    until(|| locked(&bench.done).len() == HANDS);
    let first = locked(&bench.done).clone();
    for call in first {
        assert_eq!(hands.land(call)?, Some(7));
    }
    until(|| locked(&bench.done).len() == 2 * HANDS);
    let mut done = locked(&bench.done).clone();
    done.sort_unstable();
    assert_eq!((done, bench.most.load(Ordering::SeqCst)), ((1..=6).collect(), HANDS));
    Ok(())
}

#[test]
fn what_a_model_that_leaves_had_waiting_is_never_prepared_and_what_was_underway_belongs_to_nobody() -> Tested {
    let bench = Arc::new(Bench::default());
    let mut hands = PictureHands::new(1, PictureMeans::threads(), hearing(&bench));
    for (call, model) in [(1, 7), (2, 7), (3, 8)] {
        hands.begin(model, job(call)?)?;
    }
    until(|| bench.at_once.load(Ordering::SeqCst) == 1);
    assert_eq!(hands.leave(7), [1, 2]);
    bench.gate.release();
    until(|| locked(&bench.done).len() == 1);
    assert_eq!(hands.land(1)?, None);
    until(|| locked(&bench.done).len() == 2);
    assert_eq!((locked(&bench.done).clone(), hands.land(3)?), (vec![1, 3], Some(8)));
    Ok(())
}

#[test]
fn why_a_picture_could_not_be_prepared_is_said() {
    let broke = || sift_sched::pool::Lost::Broke("a fault of its own".to_owned());
    let misread = || Breakdown::Misread { word: 3 };
    assert_eq!(PictureFault::Broke(broke()).to_string(), broke().to_string());
    assert_eq!(PictureFault::Unfit(misread()).to_string(), misread().to_string());
    let refusals = [
        (PictureRefused::OtherWork, "the model does not do the work that was asked of it"),
        (PictureRefused::Full, "the worker holds more pictures than its agent may send ahead"),
    ];
    for (refused, said) in refusals {
        assert_eq!(PictureFault::Refused(refused).to_string(), said);
    }
}
