use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::{Clock, Deadline};
use sift_infer::prepared::{PreparedOn, PreparedOpened, kept_or_anew};
use sift_infer::prepared_parts::{layout_parts, prepared_layout};
use sift_infer::session::opening::{PreparedParts, ReaderRoute};
use sift_infer::session::seating::SeatFault;
use sift_infer::session::viewing::Viewing;
use sift_infer::session::{Breakdown, Preparing};
use sift_infer::work::held::LoadLanded;
use sift_model::package::Device;
use sift_model::prepared_record::{LoadAsked, PreparedFor, preparing_left};
use sift_model::unfit::Unfit;
use sift_proto::lengths::RowLengths;
use sift_proto::worker::{ModelFacts, PictureWindow, WorkerNews};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::{Memory, refuse_a_read, refuse_a_removal, refuse_a_write};
use sift_testkit::runtime::shared;
use sift_testkit::tiny_layout::{CellScores, PLAN_SIDE};

use crate::Tested;
use crate::layout_package::layout_bench;
use crate::reading_decoder::bench;

const PLACE: &str = "place";
const DEVICE: &str = "Fictional GPU 9000 with the driver 610.5";
const PREPARING: Duration = Duration::from_hours(1);
const PROVIDED: &str = "onnxruntime_providers_nv_tensorrt_rtx";
const NO_ROOM: &str = "the provider could not deserialize the engine";
const ALTERED: &str = "its file step/step.engine was no longer as sift had written it";
const ANEW: &str = "what had been prepared of it for this device was cleared and prepared anew";

fn engine() -> PathBuf {
    Path::new(PLACE).join("step").join("step.engine")
}

fn sound_engine() -> Vec<u8> {
    vec![7; 2 << 20]
}

fn altered_engine() -> Vec<u8> {
    let mut bytes = sound_engine();
    bytes.iter_mut().skip(1_000).take(1).for_each(|byte| *byte = 8);
    bytes
}

#[derive(Clone, Copy)]
enum Ends {
    Well,
    Roomless,
    Misread,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Found {
    Kept,
    Nothing,
}

struct Shelf {
    files: Memory,
    clock: Arc<Still>,
    found: RefCell<Vec<Found>>,
    device: &'static str,
}

impl Shelf {
    fn bare() -> Self {
        let clock = Arc::new(Still::default());
        let shown: Arc<dyn Clock> = Arc::<Still>::clone(&clock);
        Self { files: Memory::from(shown), clock, found: RefCell::default(), device: DEVICE }
    }

    fn prepared() -> Result<Self, String> {
        let shelf = Self::bare();
        shelf.opened(&[Ends::Well])?;
        shelf.found.borrow_mut().clear();
        Ok(shelf)
    }

    fn opened(&self, ends: &[Ends]) -> Result<Vec<String>, String> {
        let open = |preparing: Preparing| {
            self.clock.advance(PREPARING);
            let mut found = self.found.borrow_mut();
            let end = ends.get(found.len()).copied().unwrap_or(Ends::Roomless);
            let lies = self.files.length(&engine()).is_ok();
            assert_eq!(preparing, if lies { Preparing::Kept } else { Preparing::Anew });
            found.push(if lies { Found::Kept } else { Found::Nothing });
            if !lies {
                self.files
                    .write(&engine(), &sound_engine())
                    .map_err(|failure| Breakdown::Unrecorded(Unfit::Unreadable(failure)))?;
            }
            match end {
                Ends::Well => Ok(()),
                Ends::Roomless => Err(Breakdown::Runtime(NO_ROOM.to_owned())),
                Ends::Misread => Err(Breakdown::Misread { word: 3 }),
            }
        };
        let same = ContentHash::of(b"asked");
        let made_for = PreparedFor { device: self.device.to_owned(), libraries: same, package: same, shapes: same };
        let deadline = || Deadline::within(self.clock.as_ref(), Duration::from_secs(60));
        let on = PreparedOn {
            files: &self.files,
            folder: Path::new(PLACE),
            made_for: &made_for,
            clock: self.clock.as_ref(),
            deadline: &deadline,
        };
        let opened = kept_or_anew(&on, open).map_err(|fault| fault.to_string());
        opened.map(|PreparedOpened { opened: (), notes }| notes)
    }

    fn seen(&self) -> Vec<Found> {
        self.found.borrow().clone()
    }
}

#[test]
fn what_was_prepared_is_recorded_and_opened_by_every_later_load() -> Tested {
    let shelf = Shelf::bare();
    for seen in
        [vec![Found::Nothing], vec![Found::Nothing, Found::Kept], vec![Found::Nothing, Found::Kept, Found::Kept]]
    {
        assert_eq!(shelf.opened(&[Ends::Well, Ends::Well, Ends::Well])?, Vec::<String>::new());
        assert_eq!(shelf.seen(), seen);
    }
    Ok(())
}

#[test]
fn how_long_preparing_took_is_recorded_for_the_price_of_the_next_time() -> Tested {
    let shelf = Shelf::prepared()?;
    shelf.opened(&[Ends::Well])?;
    let deadline = Deadline::within(shelf.clock.as_ref(), Duration::from_secs(60));
    let (same, files) = (ContentHash::of(b"asked"), &shelf.files);
    let left = |device| {
        let load = LoadAsked { device, libraries: same, package: same, shapes: Some(same) };
        preparing_left(files, Path::new(PLACE), &load, deadline)
    };
    assert_eq!([left(DEVICE)?, left("another driver")?], [Some(Duration::ZERO), Some(PREPARING)]);
    Ok(())
}

#[test]
fn what_another_driver_had_prepared_is_prepared_anew_once_and_the_note_names_both() -> Tested {
    let shelf = Shelf { device: "Fictional GPU 9000 with the driver 620.1", ..Shelf::prepared()? };
    let note = "what had been prepared of it for this device was cleared and prepared anew: it had been prepared for \
                Fictional GPU 9000 with the driver 610.5, and this is Fictional GPU 9000 with the driver 620.1";
    assert_eq!(shelf.opened(&[Ends::Well, Ends::Well])?, [note]);
    assert_eq!(shelf.opened(&[Ends::Well, Ends::Well])?, Vec::<String>::new());
    assert_eq!(shelf.seen(), [Found::Nothing, Found::Kept]);
    Ok(())
}

#[test]
fn a_load_that_finds_no_room_leaves_what_was_prepared_as_it_is_and_tells_its_own_fault() -> Tested {
    let shelf = Shelf::prepared()?;
    assert_eq!(shelf.opened(&[Ends::Roomless, Ends::Well]), Err(format!("the runtime failed: {NO_ROOM}")));
    assert_eq!(shelf.seen(), [Found::Kept]);
    assert_eq!(shelf.opened(&[Ends::Roomless, Ends::Well])?, Vec::<String>::new());
    assert_eq!(shelf.seen(), [Found::Kept, Found::Kept]);
    Ok(())
}

#[test]
fn an_engine_that_does_not_open_and_was_altered_is_prepared_anew_and_the_cause_is_told() -> Tested {
    let shelf = Shelf::prepared()?;
    shelf.files.remove(&engine())?;
    shelf.files.write(&engine(), &altered_engine())?;
    let why = format!("{ANEW}: {ALTERED} (the runtime failed: {NO_ROOM})");
    assert_eq!(shelf.opened(&[Ends::Roomless, Ends::Well])?, [why]);
    assert_eq!(shelf.seen(), [Found::Kept, Found::Nothing]);
    assert_eq!(shelf.opened(&[Ends::Well, Ends::Well, Ends::Well])?, Vec::<String>::new());
    Ok(())
}

fn faults() -> Vec<(Breakdown, bool)> {
    vec![
        (Breakdown::Misread { word: 3 }, true),
        (Breakdown::Mislaid { place: 1 }, true),
        (Breakdown::Reference { cosine: 0.5, bound: 0.9 }, true),
        (Breakdown::Score { gap: 2.0, bound: 0.1 }, true),
        (Breakdown::Number, true),
        (Breakdown::Length, true),
        (Breakdown::Unrecorded(Unfit::part("reference.json", "states otherwise")), true),
        (Breakdown::Runtime(NO_ROOM.to_owned()), false),
        (Breakdown::Shape("[1]".to_owned()), false),
        (Breakdown::Library { path: PathBuf::from("a.dll"), cause: "gone".to_owned() }, false),
        (Breakdown::Seating(SeatFault::Unfolded { room: 1 }), false),
        (Breakdown::Unrecorded(Unfit::Record("is missing".to_owned())), false),
        (Breakdown::Empty, false),
    ]
}

#[test]
fn only_an_answer_other_than_the_reference_disproves_what_was_prepared() {
    for (fault, disproved) in faults() {
        assert_eq!(fault.disproves(), disproved, "{fault}");
    }
}

#[test]
fn a_model_that_answers_other_than_its_reference_is_prepared_anew_and_the_cause_is_told() -> Tested {
    let shelf = Shelf::prepared()?;
    let cause = "the reference check failed at place 3 of what the reader writes";
    assert_eq!(shelf.opened(&[Ends::Misread, Ends::Well])?, [format!("{ANEW}: {cause}")]);
    assert_eq!(shelf.seen(), [Found::Kept, Found::Nothing]);
    let again = shelf.opened(&[Ends::Well, Ends::Well, Ends::Misread, Ends::Roomless]);
    let both = format!(
        "the runtime failed: {NO_ROOM}; what had been prepared of it for this device was being made anew: \
                        {cause}"
    );
    assert_eq!(again, Err(both));
    Ok(())
}

#[test]
fn what_was_not_finished_while_it_was_prepared_is_never_opened() -> Tested {
    let shelf = Shelf::bare();
    assert_eq!(shelf.opened(&[Ends::Roomless]), Err(format!("the runtime failed: {NO_ROOM}")));
    assert_eq!(shelf.files.length(&engine())?, 2 << 20);
    assert_eq!(shelf.opened(&[Ends::Roomless, Ends::Well])?, [format!("{ANEW}: preparing it had not been finished")]);
    assert_eq!(shelf.seen(), [Found::Nothing, Found::Nothing]);
    Ok(())
}

#[test]
fn a_load_that_fails_while_what_was_prepared_cannot_be_read_tells_both_and_clears_nothing() -> Tested {
    let shelf = Shelf::prepared()?;
    refuse_a_read(&shelf.files.faults, "step.engine");
    let both = format!(
        "the runtime failed: {NO_ROOM}; whether what had been prepared of it was altered could not be read: {}: the \
         fake files refused this read",
        Path::new(PLACE).join("step/step.engine").display()
    );
    assert_eq!(shelf.opened(&[Ends::Roomless, Ends::Well]), Err(both));
    assert_eq!(shelf.seen(), [Found::Kept]);
    Ok(())
}

#[test]
fn what_was_prepared_and_cannot_be_cleared_is_told_with_the_first_cause_and_not_tried_again() -> Tested {
    let shelf = Shelf::prepared()?;
    let gone = Failure::Refused { path: PathBuf::from(PLACE), reason: "the disk is gone".to_owned() };
    refuse_a_removal(&shelf.files.faults, PLACE, gone);
    let said = shelf.opened(&[Ends::Misread, Ends::Well]).err().ok_or("opened though it could not be cleared")?;
    assert!(said.contains("the disk is gone") && said.contains("failed at place 3"), "{said}");
    assert_eq!(shelf.seen(), [Found::Kept]);
    Ok(())
}

#[test]
fn a_model_whose_preparing_cannot_be_recorded_is_used_and_it_is_told() -> Tested {
    let shelf = Shelf::bare();
    refuse_a_write(&shelf.files.faults, "prepared.json");
    let notes = shelf.opened(&[Ends::Well])?;
    let draft = Path::new(PLACE).join("prepared.json.new");
    let told = format!(
        "what was prepared of it for this device could not be recorded, so its next load prepares it again: {}: the \
         fake files refused this write",
        draft.display()
    );
    assert_eq!(notes, [told]);
    Ok(())
}

#[test]
fn what_was_noted_of_a_load_is_told_before_the_model_is_told_as_loaded() {
    let facts = ModelFacts {
        package: ContentHash::of(b"package"),
        width: 0,
        lengths: RowLengths::every(0),
        most_rows: 1,
        sizes: vec![1],
        window: PictureWindow::default(),
        apart: false,
    };
    let notes = vec!["one".to_owned(), "two".to_owned()];
    let news = LoadLanded { model: 7, facts: facts.clone(), micros: 5, notes }.news();
    let told = |note: &str| WorkerNews::Noted { model: 7, note: note.to_owned() };
    assert_eq!(news, [told("one"), told("two"), WorkerNews::Loaded { model: 7, facts, micros: 5 }]);
}

#[test]
fn a_part_is_opened_from_what_was_prepared_of_it_and_else_from_the_packages_graph() -> Tested {
    let layout = layout_bench(PLAN_SIDE, CellScores::Varied)?;
    let (parts, runtime) = (layout_parts(&layout.folder().join("place")), shared()?);
    let said = || prepared_layout(runtime, &layout.package, &parts).err().map(|fault| fault.to_string());
    let context = parts.folder.join("layout").join("context.onnx");
    let graph = layout.package.files(Device::Cpu).graph;
    let told = said().ok_or("opened without the provider")?;
    assert!(told.starts_with(&format!("the runtime failed: {}: ", graph.display())), "{told}");
    assert!(told.contains(PROVIDED), "{told}");
    std::fs::create_dir_all(context.parent().ok_or("a folder")?)?;
    std::fs::write(&context, b"no context")?;
    let kept = said().ok_or("opened without the provider")?;
    assert!(kept.starts_with(&format!("the runtime failed: {}: ", context.display())), "{kept}");
    Ok(())
}

#[test]
fn a_part_whose_shapes_are_not_told_is_not_opened_on_the_provider() -> Tested {
    let bench = bench()?;
    let parts = PreparedParts { folder: bench.folder(), parts: BTreeMap::new(), ahead: Vec::new() };
    let refused = Viewing::open(shared()?, &bench.half.sight, ReaderRoute::Prepared(&parts));
    let said = "the runtime failed: the provider was told no shapes for the part `sight`";
    assert_eq!(refused.err().map(|fault| fault.to_string()).as_deref(), Some(said));
    Ok(())
}
