use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_model::libraries::ModelRoute;
use sift_model::prepared_record::{PreparedFor, PreparedRecord, PreparingDone};
use sift_model::prepared_shapes::{ShapesAsked, row_shapes, shapes_hash};
use sift_model::rung::Rung;
use sift_model::supplied::supplied;
use sift_model::unfit::Unfit;
use sift_proto::worker::{ModelForm, ModelKind};
use sift_store::failure::Failure;
use sift_store::files::{Files, clear};

use crate::parts::Tested;
use crate::priced::{CARD, CARD_GRAPH, PACKAGE, ROWED, Shelf};

const TOOK: Duration = Duration::from_secs(40);
const ROWS: u32 = 32;

fn place_of(number: u32) -> PathBuf {
    Path::new(PACKAGE).join(format!("engines/rtx/fictional-gpu-9000/{number}"))
}

fn made_for(kind: ModelKind) -> PreparedFor {
    let of_rows = ROWED.iter().find(|(rowed, _)| *rowed == kind).map(|(_, purpose)| {
        let ShapesAsked { parts, ahead } = row_shapes(*purpose, Rung { rows: ROWS, tokens: 4096 });
        shapes_hash(&parts, &ahead)
    });
    PreparedFor {
        device: format!("{CARD} with the driver 610.5"),
        libraries: ContentHash::of(b"libraries"),
        package: ContentHash::of(b"package"),
        shapes: of_rows.unwrap_or_else(|| ContentHash::of(b"shapes")),
    }
}

fn record(shelf: &Shelf, place: &Path, made_for: PreparedFor) -> Result<(), Failure> {
    let done = PreparingDone { made_for, took: TOOK };
    PreparedRecord::of(&shelf.files, place, done, shelf.deadline)?.keep(&shelf.files, place)
}

fn preparing_on(shelf: &Shelf, kind: ModelKind, number: u32) -> Result<Option<Duration>, Unfit> {
    Ok(shelf.readied_on(kind, number)?.forms.last().map(|form| form.preparing))
}

fn prepared_shelf() -> Result<Shelf, Failure> {
    let shelf = Shelf::new();
    shelf.lay(CARD_GRAPH, &vec![7; 8 << 20])?;
    shelf.files.write(&place_of(0).join("rows/context.onnx"), b"a context")?;
    Ok(shelf)
}

#[test]
fn a_form_that_was_prepared_for_another_load_than_the_one_to_come_has_still_to_be_prepared() -> Tested {
    let other = ContentHash::of(b"another");
    for (kind, _) in ROWED {
        let shelf = prepared_shelf()?;
        let own = made_for(kind);
        let cases = [
            ("the same", own.clone(), Duration::ZERO),
            ("another package", PreparedFor { package: other, ..own.clone() }, TOOK),
            ("other libraries", PreparedFor { libraries: other, ..own.clone() }, TOOK),
            ("other shapes", PreparedFor { shapes: other, ..own.clone() }, TOOK),
        ];
        for (what, made_for, left) in cases {
            record(&shelf, &place_of(0), made_for)?;
            assert_eq!(preparing_on(&shelf, kind, 0)?, Some(left), "{kind:?}: {what}");
        }
        record(&shelf, &place_of(0), own)?;
        clear(&shelf.files, &place_of(0).join("rows/context.onnx"))?;
        assert_eq!(preparing_on(&shelf, kind, 0)?, Some(TOOK), "{kind:?}: a file is gone");
    }
    Ok(())
}

#[test]
fn what_was_prepared_for_a_page_model_is_judged_by_all_but_its_shapes_which_only_its_worker_knows() -> Tested {
    let (kind, other) = (ModelKind::Reading, ContentHash::of(b"another"));
    let (shelf, own) = (prepared_shelf()?, made_for(kind));
    for (made_for, left) in [
        (PreparedFor { shapes: other, ..own.clone() }, Duration::ZERO),
        (PreparedFor { package: other, ..own.clone() }, TOOK),
        (PreparedFor { libraries: other, ..own }, TOOK),
    ] {
        record(&shelf, &place_of(0), made_for.clone())?;
        assert_eq!(preparing_on(&shelf, kind, 0)?, Some(left), "{made_for:?}");
    }
    Ok(())
}

#[test]
fn a_card_is_priced_by_what_lies_in_the_place_of_its_own_number_which_its_load_asks_for() -> Tested {
    let (kind, guessed) = (ModelKind::Embedding, Duration::from_millis(1_500));
    let shelf = prepared_shelf()?;
    record(&shelf, &place_of(0), made_for(kind))?;
    for (number, left) in [(0, Duration::ZERO), (1, guessed)] {
        let form = shelf.readied_on(kind, number)?.forms.pop().ok_or("no form")?;
        assert_eq!(form.preparing, left);
        let ModelForm::Prepared { folder, .. } = form.form else { return Err("not prepared".into()) };
        assert_eq!(Path::new(&folder), place_of(number));
    }
    Ok(())
}

#[test]
fn a_form_is_first_guessed_to_run_as_fast_as_setup_tells_of_its_route() -> Tested {
    for (kind, _) in ROWED {
        let shelf = Shelf::new();
        shelf.lay(CARD_GRAPH, b"g")?;
        shelf.lay("graphs.cpu/model.onnx", b"g")?;
        shelf.built(4)?;
        let told = [ModelRoute::TensorRt, ModelRoute::Rtx, ModelRoute::Cpu].map(|route| {
            let speed = supplied(route).and_then(|libraries| u32::try_from(libraries.speed).ok());
            speed.map(|speed| f64::from(speed).recip())
        });
        let forms = [shelf.readied(kind)?.forms, shelf.bare(kind, 32, 4)?.forms].concat();
        assert_eq!(forms.iter().map(|form| Some(form.each)).collect::<Vec<_>>(), told, "{kind:?}");
    }
    Ok(())
}

#[test]
fn a_form_that_is_not_yet_prepared_says_how_long_that_takes_and_one_that_is_says_nothing() -> Tested {
    let (guessed, took) = (Duration::from_millis(1_500), TOOK);
    let place = place_of(0);
    for (kind, graph) in [(ModelKind::Embedding, CARD_GRAPH), (ModelKind::Reading, "graphs.gpu/decoder.onnx")] {
        let shelf = Shelf::new();
        shelf.lay(graph, &vec![7; 8 << 20])?;
        shelf.built(4)?;
        let left = || -> Result<Vec<Duration>, Unfit> {
            let forms = shelf.readied(kind)?.forms;
            Ok(forms.iter().map(|form| form.preparing).collect())
        };
        assert_eq!(left()?, [Duration::ZERO, guessed], "{kind:?}");
        for (driver, wanted) in [("611.0", took), ("610.5", Duration::ZERO)] {
            let made_for = PreparedFor { device: format!("{CARD} with the driver {driver}"), ..made_for(kind) };
            record(&shelf, &place, made_for)?;
            assert_eq!(left()?, [Duration::ZERO, wanted], "{kind:?} {driver}");
        }
    }
    Ok(())
}
