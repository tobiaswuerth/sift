use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::page::{DecoderTask, PageEnd};
use sift_encode::paging::{MOST_PAGE_CROPS, PageLooker};
use sift_encode::{CallShape, Decoder, ModelSeam, ModelStanding, ModelTold, Outliner, Submitted, WorkerFault};
use sift_proto::calls::{CropAsked, OutlinedRegion};
use sift_proto::page::Picture;
use sift_proto::reading::PageText;
use sift_testkit::looking::looker;
use sift_testkit::reader::{PageLot, ReaderFake};

use crate::rig::{Tested, alone, decoder, outliner, picture, text, told, used, written};

const PAGE_UNOUTLINED: &str = "the model answered no regions for the page: use the same sift on both ends";

type Outlined = Result<Vec<Vec<OutlinedRegion>>, WorkerFault>;
type Said = Result<PageText, WorkerFault>;
type Decides = dyn Fn(&CropAsked, usize) -> Result<Said, WorkerFault> + Send + Sync;

enum Outlining {
    Untaken(WorkerFault),
    Taken(Outlined),
}

struct Deciding {
    decide: Box<Decides>,
    asked: Mutex<Vec<(DecoderTask, u32, u32)>>,
}

impl ModelSeam for Outlining {
    fn told(&self) -> ModelTold {
        told()
    }

    fn standing(&self) -> ModelStanding {
        ModelStanding { shape: CallShape { size: 1, rows: 1 }, roomy: true }
    }
}

impl Outliner for Outlining {
    fn outline(&self, _pages: Vec<Picture>) -> Result<Submitted<Vec<Vec<OutlinedRegion>>>, WorkerFault> {
        match self {
            Self::Untaken(fault) => Err(fault.clone()),
            Self::Taken(outlined) => {
                let taken = outlined.clone();
                Ok(Submitted::new(move || taken))
            }
        }
    }
}

impl ModelSeam for Deciding {
    fn told(&self) -> ModelTold {
        told()
    }

    fn standing(&self) -> ModelStanding {
        ModelStanding { shape: CallShape { size: 1, rows: 1 }, roomy: true }
    }
}

impl Decoder for Deciding {
    fn write(&self, crop: CropAsked) -> Result<Submitted<PageText>, WorkerFault> {
        let nth = {
            let mut asked = locked(&self.asked);
            asked.push((crop.task, crop.picture.width(), crop.picture.height()));
            asked.len()
        };
        let said = (self.decide)(&crop, nth)?;
        Ok(Submitted::new(move || said))
    }
}

fn deciding(decide: impl Fn(&CropAsked, usize) -> Result<Said, WorkerFault> + Send + Sync + 'static) -> Arc<Deciding> {
    Arc::new(Deciding { decide: Box::new(decide), asked: Mutex::default() })
}

fn sized(crop: &CropAsked) -> String {
    format!("{:?} {}x{}", crop.task, crop.picture.width(), crop.picture.height())
}

fn reading() -> Arc<Deciding> {
    deciding(|crop, _| Ok(Ok(text(&sized(crop)))))
}

fn region(label: &str, box_of: [f32; 4], said: &str, owed: Option<DecoderTask>) -> OutlinedRegion {
    let [left, top, right, bottom] = box_of;
    let corners = [left, top, right, top, right, bottom, left, bottom];
    OutlinedRegion { label: label.to_owned(), corners, text: said.to_owned(), owed }
}

fn mixed() -> Vec<OutlinedRegion> {
    vec![
        region("text", [0.0, 0.0, 32.0, 10.0], "", Some(DecoderTask::Text)),
        region("table", [0.0, 12.0, 32.0, 24.0], "", Some(DecoderTask::Table)),
        region("display_formula", [0.0, 26.0, 20.0, 36.0], "", Some(DecoderTask::Formula)),
        region("text", [0.0, 40.0, 32.0, 50.0], "read by the lines", None),
    ]
}

fn page_of(outlined: Vec<OutlinedRegion>, reader: Arc<Deciding>) -> PageLooker {
    let outlining = Arc::new(Outlining::Taken(Ok(vec![outlined])));
    PageLooker { outliner: outlining, reader, describer: None, lined: false }
}

fn lined(outlined: Vec<OutlinedRegion>, reader: Arc<Deciding>) -> Arc<PageLooker> {
    Arc::new(PageLooker { lined: true, ..page_of(outlined, reader) })
}

fn unlined(outlined: Vec<OutlinedRegion>, reader: Arc<Deciding>) -> Arc<PageLooker> {
    Arc::new(page_of(outlined, reader))
}

fn page() -> Result<Picture, sift_core::wire::Damaged> {
    picture(32, 64, 7)
}

fn looked(looker: &Arc<PageLooker>) -> Result<Said, Box<dyn std::error::Error>> {
    Ok(looker.look(page()?)?.finish())
}

#[test]
fn a_page_without_regions_is_empty_and_whole() -> Tested {
    for build in [lined, unlined] {
        let reader = reading();
        let looker = build(Vec::new(), Arc::clone(&reader));
        assert_eq!(looked(&looker)?, Ok(text("")));
        assert_eq!(locked(&reader.asked).len(), 0);
    }
    Ok(())
}

#[test]
fn an_unlined_page_joins_the_texts_of_its_crops_in_the_order_of_its_regions() -> Tested {
    let reader = reading();
    let looker = unlined(mixed(), Arc::clone(&reader));
    assert_eq!(looked(&looker)?, Ok(text("Text 32x10\n\nTable 32x12\n\nFormula 20x10\n\n")));
    let asked = [(DecoderTask::Text, 32, 10), (DecoderTask::Table, 32, 12), (DecoderTask::Formula, 20, 10)];
    assert_eq!(*locked(&reader.asked), asked);
    Ok(())
}

#[test]
fn a_lined_page_is_written_from_the_read_texts_and_those_of_the_lines() -> Tested {
    let reader = deciding(|crop, _| {
        let said = if crop.task == DecoderTask::Table { "   " } else { "amber" };
        Ok(Ok(text(said)))
    });
    let regions = vec![
        region("text", [0.0, 0.0, 32.0, 10.0], "first guess", Some(DecoderTask::Text)),
        region("text", [0.0, 12.0, 32.0, 24.0], "basalt", Some(DecoderTask::Table)),
        region("text", [0.0, 40.0, 32.0, 50.0], "cedar", None),
    ];
    let looker = lined(regions, reader);
    assert_eq!(looked(&looker)?, Ok(text("amber\n\nbasalt\n\ncedar")));
    Ok(())
}

#[test]
fn a_picture_goes_to_the_describer_and_without_one_to_the_reader() -> Tested {
    let pictured = vec![region("image", [0.0, 0.0, 16.0, 16.0], "", Some(DecoderTask::Picture))];
    let (reader, describer) = (reading(), deciding(|_, _| Ok(Ok(text("  a drawing of a fern  ")))));
    let second_model: Arc<dyn Decoder> = Arc::<Deciding>::clone(&describer);
    let looker =
        Arc::new(PageLooker { describer: Some(second_model), ..page_of(pictured.clone(), Arc::clone(&reader)) });
    assert_eq!(looked(&looker)?, Ok(text("a drawing of a fern\n\n")));
    assert_eq!((locked(&reader.asked).len(), locked(&describer.asked).len()), (0, 1));
    let undescribed = unlined(pictured, Arc::clone(&reader));
    assert_eq!(looked(&undescribed)?, Ok(text("Picture 16x16\n\n")));
    assert_eq!(locked(&reader.asked).len(), 1);
    Ok(())
}

#[test]
fn a_crop_below_the_least_side_is_not_sent_and_keeps_what_the_lines_said() -> Tested {
    let reader = reading();
    let regions = vec![
        region("text", [0.0, 0.0, 3.0, 20.0], "narrow", Some(DecoderTask::Text)),
        region("text", [0.0, 30.0, 20.0, 33.0], "flat", Some(DecoderTask::Text)),
        region("text", [0.0, 40.0, 4.0, 44.0], "", Some(DecoderTask::Text)),
    ];
    let looker = lined(regions, Arc::clone(&reader));
    assert_eq!(looked(&looker)?, Ok(text("narrow\n\nflat\n\nText 4x4")));
    assert_eq!(*locked(&reader.asked), [(DecoderTask::Text, 4, 4)]);
    Ok(())
}

#[test]
fn a_crowded_decoder_is_asked_again_when_it_has_room() -> Tested {
    let reader = deciding(|crop, nth| if nth <= 2 { Err(WorkerFault::Crowded) } else { Ok(Ok(text(&sized(crop)))) });
    let regions = vec![region("text", [0.0, 0.0, 32.0, 10.0], "", Some(DecoderTask::Text))];
    let looker = unlined(regions, Arc::clone(&reader));
    let pending = looker.look(page()?)?;
    assert!(!pending.arrived(Duration::ZERO));
    assert!(pending.arrived(Duration::ZERO));
    assert_eq!(pending.finish(), Ok(text("Text 32x10\n\n")));
    assert_eq!(locked(&reader.asked).len(), 3);
    Ok(())
}

#[test]
fn a_crop_the_decoder_refuses_is_left_out_and_the_rest_are_joined() -> Tested {
    for at_once in [true, false] {
        let reader = deciding(move |crop, nth| {
            let refusal = WorkerFault::Refused("the crop is too dark".to_owned());
            match nth {
                2 if at_once => Err(refusal),
                2 => Ok(Err(refusal)),
                _ => Ok(Ok(text(&sized(crop)))),
            }
        });
        let looker = unlined(mixed(), reader);
        assert_eq!(looked(&looker)?, Ok(text("Text 32x10\n\nFormula 20x10\n\n")));
    }
    Ok(())
}

#[test]
fn a_decoder_that_ends_or_is_lost_fails_the_page() -> Tested {
    let faults = [WorkerFault::Ended("the worker ended".to_owned()), WorkerFault::Unreachable("gone".to_owned())];
    for fault in faults {
        for at_once in [true, false] {
            let lost = fault.clone();
            let reader = deciding(move |_, _| if at_once { Err(lost.clone()) } else { Ok(Err(lost.clone())) });
            let looker = unlined(mixed(), reader);
            assert_eq!(looked(&looker)?, Err(fault.clone()));
        }
    }
    Ok(())
}

#[test]
fn a_page_ends_as_its_worst_crop_ended() -> Tested {
    let cases = [
        ([PageEnd::Whole, PageEnd::AtBound, PageEnd::Whole], PageEnd::AtBound),
        ([PageEnd::AtBound, PageEnd::InLoop, PageEnd::Whole], PageEnd::InLoop),
        ([PageEnd::InLoop, PageEnd::AtBound, PageEnd::Whole], PageEnd::InLoop),
        ([PageEnd::Whole, PageEnd::Whole, PageEnd::Whole], PageEnd::Whole),
    ];
    for (ends, worst) in cases {
        let reader = deciding(move |_, nth| {
            let end = ends.get(nth.saturating_sub(1)).copied().unwrap_or(PageEnd::Whole);
            Ok(Ok(PageText { text: "fir".to_owned(), end }))
        });
        let looker = unlined(mixed(), reader);
        assert_eq!(looked(&looker)?, Ok(PageText { text: "fir\n\nfir\n\nfir\n\n".to_owned(), end: worst }));
    }
    Ok(())
}

#[test]
fn a_page_with_more_regions_than_the_most_sends_only_the_most_crops() -> Tested {
    let reader = deciding(|_, _| Ok(Ok(text(""))));
    let one = region("text", [0.0, 0.0, 4.0, 4.0], "", Some(DecoderTask::Text));
    let looker = unlined(vec![one; MOST_PAGE_CROPS.saturating_add(3)], Arc::clone(&reader));
    assert_eq!(looked(&looker)?, Ok(text("")));
    assert_eq!(locked(&reader.asked).len(), MOST_PAGE_CROPS);
    Ok(())
}

#[test]
fn a_page_the_outliner_cannot_take_or_read_fails_with_its_fault() -> Tested {
    let fault = WorkerFault::Ended("the outliner ended".to_owned());
    let untaken = Arc::new(PageLooker {
        outliner: Arc::new(Outlining::Untaken(fault.clone())),
        reader: reading(),
        describer: None,
        lined: false,
    });
    assert_eq!(untaken.look(page()?).err(), Some(fault.clone()));
    let unread = Arc::new(PageLooker {
        outliner: Arc::new(Outlining::Taken(Err(fault.clone()))),
        reader: reading(),
        describer: None,
        lined: false,
    });
    assert_eq!(looked(&unread)?, Err(fault));
    let empty = Arc::new(PageLooker {
        outliner: Arc::new(Outlining::Taken(Ok(Vec::new()))),
        reader: reading(),
        describer: None,
        lined: false,
    });
    assert_eq!(looked(&empty)?, Err(WorkerFault::Refused(PAGE_UNOUTLINED.to_owned())));
    Ok(())
}

#[test]
fn crops_answered_out_of_order_are_joined_in_reading_order() -> Tested {
    let (desk, rig) = alone();
    let outlining: Arc<dyn Outliner> = Arc::new(outliner(&rig.agents, 1));
    let writing: Arc<dyn Decoder> = Arc::new(decoder(&rig.agents, 1));
    let looker = Arc::new(PageLooker { outliner: outlining, reader: writing, describer: None, lined: false });
    let pending = looker.look(page()?)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    let outline = agent.call()?.head.id;
    agent.say(&crate::rig::facts(1, 8, 1, 4))?;
    let regions = mixed();
    agent.answer(outline, sift_proto::calls::AnswerWork::Outlined { pages: vec![regions] })?;
    assert!(!pending.arrived(crate::rig::HANG));
    let calls = [agent.call()?.head.id, agent.call()?.head.id, agent.call()?.head.id];
    for (id, said) in calls.into_iter().zip(["one", "two", "three"]).rev() {
        agent.answer(id, written(said))?;
    }
    assert_eq!(pending.finish(), Ok(text("one\n\ntwo\n\nthree\n\n")));
    Ok(())
}

#[test]
fn a_page_of_the_fake_reader_comes_back_as_its_text() -> Tested {
    let fake = Arc::new(ReaderFake::with(1));
    let shown = fake.page("fern.pdf", 1, PageLot::Read(text("a fern unfolds")))?;
    assert_eq!(looker(&fake).look(shown)?.finish(), Ok(text("a fern unfolds")));
    Ok(())
}

#[test]
fn a_crop_answered_as_crowded_is_asked_again_and_its_page_is_read() -> Tested {
    let reader = deciding(|crop, nth| {
        let said = if nth == 1 { Err(WorkerFault::Crowded) } else { Ok(text(&sized(crop))) };
        Ok(said)
    });
    let regions = vec![region("text", [0.0, 0.0, 32.0, 10.0], "", Some(DecoderTask::Text))];
    let looker = unlined(regions, Arc::clone(&reader));
    assert_eq!(looked(&looker)?, Ok(text("Text 32x10\n\n")));
    assert_eq!(locked(&reader.asked).len(), 2);
    Ok(())
}

#[test]
fn a_crop_waiting_on_a_link_the_agent_refuses_ends_the_look_with_its_reason() -> Tested {
    let (desk, rig) = alone();
    let crop = region("text", [0.0, 0.0, 32.0, 10.0], "", Some(DecoderTask::Text));
    let outlining = Arc::new(Outlining::Taken(Ok(vec![vec![crop]])));
    let writing: Arc<dyn Decoder> = Arc::new(decoder(&rig.agents, 1));
    let looker = Arc::new(PageLooker { outliner: outlining, reader: writing, describer: None, lined: false });
    let pending = looker.look(page()?)?;
    assert!(!pending.arrived(Duration::ZERO));
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    agent.call()?;
    agent.say(&sift_proto::agent::AgentTold::Refused { call: 0, reason: "this agent is leaving".to_owned() })?;
    assert_eq!(pending.finish(), Err(WorkerFault::Unreachable("this agent is leaving".to_owned())));
    Ok(())
}
