use sift_core::page::DecoderTask;
use sift_infer::outlines::PageOutliner;
use sift_infer::work::page_desk::PageDesk;
use sift_model::package::Device;
use sift_proto::calls::{AnswerWork, CallWork, OutlinedRegion};
use sift_proto::page::Picture;
use sift_proto::worker::{ModelKind, WorkerNews, WorkerOrder};
use sift_testkit::runtime::shared;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny_layout::{CellScores, PLAN_SIDE};
use sift_testkit::tiny_lines::{LinePut, lined_page};

use crate::Tested;
use crate::layout_package::{LayoutBench, layout_bench};
use crate::line_package::{LinesBench, lines_bench};
use crate::page_run::{outlined_by_turns, outlined_pages};
use crate::talk::{HELD, called, greeted};

const WIDE: usize = 768;
const TALL: usize = 1024;
const DRAWN: [LinePut<'static>; 5] = [
    LinePut { text: "cab d", left: 90, top: 240 },
    LinePut { text: "dab", left: 90, top: 300 },
    LinePut { text: "a-b", left: 480, top: 260 },
    LinePut { text: "bad", left: 300, top: 500 },
    LinePut { text: "d-a", left: 90, top: 760 },
];
const LINES: u32 = 2;

fn pictured(wide: usize, tall: usize, pixels: Vec<u8>) -> Result<Picture, Box<dyn std::error::Error>> {
    Ok(Picture::new(u32::try_from(wide)?, u32::try_from(tall)?, pixels)?)
}

fn noise(seed: u64) -> Result<Picture, Box<dyn std::error::Error>> {
    let mut seeded = Seeded::new(seed);
    let pixels = (0..96 * 80 * 3).map(|_| u8::try_from(seeded.below(256)).unwrap_or(0)).collect();
    pictured(96, 80, pixels)
}

fn drawn() -> Result<Picture, Box<dyn std::error::Error>> {
    pictured(WIDE, TALL, lined_page(TALL, WIDE, &DRAWN))
}

fn labelled(layout: &LayoutBench, labels: [&str; 3]) -> Vec<String> {
    let mut held = layout.package.recipe().labels.clone();
    held.clear();
    held.extend(labels.map(str::to_owned));
    held
}

fn outlined(
    layout: &LayoutBench,
    lines: Option<&LinesBench>,
    labels: &[String],
    pages: &[Picture],
) -> Result<Vec<Vec<OutlinedRegion>>, Box<dyn std::error::Error>> {
    let outliner = PageOutliner::of(shared()?, &layout.package, Device::Cpu)?;
    let mut reader = lines.map(LinesBench::reader).transpose()?;
    outlined_pages(&mut PageDesk::new(outliner, labels.to_vec()), reader.as_mut(), pages)
}

fn owed_by(label: &str) -> Option<DecoderTask> {
    match label {
        "table" => Some(DecoderTask::Table),
        "chart" => Some(DecoderTask::Chart),
        "display_formula" | "inline_formula" => Some(DecoderTask::Formula),
        "image" | "header_image" | "footer_image" | "seal" => Some(DecoderTask::Picture),
        "number" => None,
        _ => Some(DecoderTask::Text),
    }
}

#[test]
fn without_a_line_model_every_region_owes_the_task_of_its_label_and_a_page_number_none() -> Tested {
    let layout = layout_bench(PLAN_SIDE, CellScores::Varied)?;
    let sets = [
        ["table", "text", "image"],
        ["chart", "text", "inline_formula"],
        ["text", "seal", "display_formula"],
        ["number", "text", "footer_image"],
    ];
    let pages = [noise(5)?, noise(6)?, noise(7)?];
    let mut seen = 0;
    for set in sets {
        let found = outlined(&layout, None, &labelled(&layout, set), &pages)?;
        assert_eq!(found.len(), pages.len());
        for region in found.iter().flatten() {
            assert!(set.contains(&region.label.as_str()), "{}", region.label);
            assert_eq!((region.text.as_str(), region.owed), ("", owed_by(&region.label)), "{}", region.label);
            seen += 1;
        }
    }
    assert!(seen > 0);
    Ok(())
}

#[test]
fn a_page_beside_others_is_outlined_as_it_is_alone() -> Tested {
    let layout = layout_bench(PLAN_SIDE, CellScores::Varied)?;
    let labels = labelled(&layout, ["table", "text", "image"]);
    let pages = [noise(5)?, noise(6)?, noise(7)?];
    let together = outlined(&layout, None, &labels, &pages)?;
    for (page, wanted) in pages.iter().zip(&together) {
        assert_eq!(&outlined(&layout, None, &labels, std::slice::from_ref(page))?, &vec![wanted.clone()]);
    }
    Ok(())
}

#[test]
fn with_a_line_model_the_words_of_the_lines_are_there_and_only_what_is_no_text_is_owed() -> Tested {
    let layout = layout_bench(PLAN_SIDE, CellScores::Varied)?;
    let lines = lines_bench()?;
    let labels = labelled(&layout, ["table", "text", "text"]);
    let found = outlined(&layout, Some(&lines), &labels, &[drawn()?])?;
    let regions = found.first().ok_or("a page")?;
    let texts: Vec<&str> = regions.iter().map(|region| region.text.as_str()).filter(|text| !text.is_empty()).collect();
    assert_eq!(texts, ["d-a", "a-b", "cab d\ndab", "bad"]);
    for region in regions {
        let wanted = owed_by(&region.label).filter(|task| *task != DecoderTask::Text);
        assert_eq!(region.owed, wanted, "{}", region.label);
    }
    Ok(())
}

#[test]
fn a_table_that_lies_mostly_in_another_is_outlined_once() -> Tested {
    let layout = layout_bench(192, CellScores::Alike)?;
    let lines = lines_bench()?;
    let labels = labelled(&layout, ["table"; 3]);
    let blank = pictured(WIDE, TALL, lined_page(TALL, WIDE, &[]))?;
    let found = outlined(&layout, Some(&lines), &labels, &[blank])?;
    let tables = found.iter().flatten().filter(|region| region.label == "table").count();
    assert_eq!(tables, 1);
    Ok(())
}

#[test]
fn the_worker_outlines_pages_with_and_without_the_lines_model() -> Tested {
    let layout = layout_bench(PLAN_SIDE, CellScores::Varied)?;
    let lines = lines_bench()?;
    let mut talk = greeted()?;
    talk.loaded(HELD, ModelKind::Layout, &layout.folder())?;
    talk.loaded(LINES, ModelKind::Lines, &lines.folder())?;
    let labels = layout.package.recipe().labels.clone();
    let pages = [drawn()?, noise(5)?];
    let plain = outlined(&layout, None, &labels, &pages)?;
    let lettered = outlined(&layout, Some(&lines), &labels, &pages)?;
    let asked = [(None, &plain), (Some(LINES), &lettered), (None, &plain)];
    for (first, (beside, wanted)) in (1_u64..).step_by(2).zip(asked) {
        for (id, (page, regions)) in (first..).zip(pages.iter().zip(wanted)) {
            let work = CallWork::Outline { pages: vec![page.clone()], lines: beside };
            let answered = outlined_by_turns(&mut talk, id, HELD, work)?;
            assert_eq!(answered, AnswerWork::Outlined { pages: vec![regions.clone()] }, "lines {beside:?}");
        }
    }
    Ok(())
}

#[test]
fn the_answer_of_a_page_says_what_its_own_turns_took_together() -> Tested {
    let layout = layout_bench(PLAN_SIDE, CellScores::Varied)?;
    let lines = lines_bench()?;
    let mut talk = greeted()?;
    talk.loaded(HELD, ModelKind::Layout, &layout.folder())?;
    talk.loaded(LINES, ModelKind::Lines, &lines.folder())?;
    talk.tell(&called(1, HELD, CallWork::Outline { pages: vec![drawn()?], lines: Some(LINES) }))?;
    let (mut turns, mut said) = (Vec::new(), None);
    while said.is_none() || turns.len() < 2 {
        match talk.hear()? {
            WorkerNews::Waits { model } => talk.tell(&WorkerOrder::Turn { model })?,
            WorkerNews::Turned { micros, .. } => turns.push(micros),
            WorkerNews::Answer(answer) => said = Some(answer.micros),
            other @ (WorkerNews::Greeted { .. }
            | WorkerNews::Loaded { .. }
            | WorkerNews::Unloaded { .. }
            | WorkerNews::Sign(_)
            | WorkerNews::Failed { .. }
            | WorkerNews::Refused { .. }
            | WorkerNews::Unrecorded { .. }
            | WorkerNews::Aside { .. }
            | WorkerNews::Back
            | WorkerNews::Noted { .. }) => return Err(format!("not of a page: {other:?}").into()),
        }
    }
    assert_eq!(said, Some(turns.iter().sum()));
    Ok(())
}

#[test]
fn an_outline_asked_of_a_model_that_is_not_held_is_refused_and_the_worker_goes_on() -> Tested {
    let mut talk = greeted()?;
    let refused = talk.call(3, HELD, CallWork::Outline { pages: vec![noise(1)?], lines: None })?;
    let reason = "the worker does not hold that model".to_owned();
    assert_eq!(refused, WorkerNews::Refused { call: 3, reason });
    assert!(matches!(talk.call(4, HELD, CallWork::Encode { rows: Vec::new() })?, WorkerNews::Refused { .. }));
    Ok(())
}
