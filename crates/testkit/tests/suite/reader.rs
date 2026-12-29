use std::sync::Arc;

use sift_core::page::{DecoderTask, PageEnd};
use sift_encode::{ModelSeam, ModelTold, Outliner, WorkerFault};
use sift_proto::calls::{CropAsked, OutlinedRegion};
use sift_proto::reading::PageText;
use sift_testkit::looking::{decoder, looker, outliner, read_through};
use sift_testkit::reader::{
    PageLot, READER_GONE, REFUSED_PAGE, ReaderFake, being_written, derived_text, describe_figure, figure_name,
    page_name, pictured, reading_model, shown_as, whole,
};
use sift_testkit::recall::{LineRecall, lent_on};

type Tested = Result<(), Box<dyn std::error::Error>>;

fn read(
    fake: &Arc<ReaderFake>,
    number: u32,
    lot: PageLot,
) -> Result<Result<PageText, WorkerFault>, Box<dyn std::error::Error>> {
    let picture = fake.page("quay.pdf", number, lot)?;
    Ok(read_through(&looker(fake), &picture))
}

#[test]
fn the_picture_of_a_fake_page_tells_its_file_and_its_number() -> Tested {
    let picture = pictured("quay.pdf", 7)?;
    assert_eq!((picture.width(), picture.height(), picture.pixels().len()), (4, 4, 48));
    assert_eq!(pictured("quay.pdf", 7)?, picture);
    for other in [pictured("quay.pdf", 8)?, pictured("pier.pdf", 7)?] {
        assert_ne!(other, picture);
    }
    Ok(())
}

#[test]
fn a_fake_page_model_names_the_reading_model() {
    let fake = Arc::new(ReaderFake::with(1));
    let named = ModelTold { package: reading_model(), width: 0, longest: 8192 };
    assert_eq!([outliner(&fake).told(), decoder(&fake).told()], [named, named]);
}

#[test]
fn a_looked_at_page_is_answered_as_its_lot_says() -> Tested {
    let fake = Arc::new(ReaderFake::with(1));
    assert_eq!(read(&fake, 1, PageLot::Read(whole("marl")))?, Ok(whole("marl")));
    let bounded = PageText { text: "chalk".to_owned(), end: PageEnd::AtBound };
    assert_eq!(read(&fake, 2, PageLot::Read(bounded.clone()))?, Ok(bounded));
    assert_eq!(read(&fake, 3, PageLot::Refused)?, Err(WorkerFault::Refused(REFUSED_PAGE.to_owned())));
    assert_eq!(read(&fake, 4, PageLot::Ends)?, Err(WorkerFault::Ended(READER_GONE.to_owned())));
    assert_eq!(read(&fake, 5, PageLot::EndsOnce(whole("flint")))?, Err(WorkerFault::Ended(READER_GONE.to_owned())));
    assert_eq!(read_through(&looker(&fake), &pictured("quay.pdf", 5)?), Ok(whole("flint")));
    assert_eq!(fake.asked(0).len(), 6);
    let refused = CropAsked { task: DecoderTask::Text, picture: pictured("quay.pdf", 3)? };
    assert_eq!(looker(&fake).reader.write(refused)?.finish()?, whole(&derived_text(&pictured("quay.pdf", 3)?)));
    Ok(())
}

#[test]
fn a_held_page_gives_its_place_to_nobody_until_it_is_let_go() -> Tested {
    let fake = Arc::new(ReaderFake::with(1));
    let page = fake.page("quay.pdf", 1, PageLot::Held(whole("marl")))?;
    let (crop, models) = (|| CropAsked { task: DecoderTask::Text, picture: page.clone() }, looker(&fake));
    models.outliner.outline(vec![page.clone()])?.finish()?;
    assert_eq!(being_written(&fake, 0).len(), 0);
    assert_eq!(models.reader.write(crop()).err(), Some(WorkerFault::Crowded));
    assert_eq!(being_written(&fake, 1), [page_name("quay.pdf", 1)]);
    assert_eq!((outliner(&fake).standing().roomy, fake.asked(1)), (false, vec![page_name("quay.pdf", 1)]));
    fake.let_go("quay.pdf", 1);
    assert_eq!(models.reader.write(crop())?.finish()?, whole("marl"));
    assert_eq!((outliner(&fake).standing().roomy, fake.most_side_by_side()), (true, 1));
    Ok(())
}

#[test]
fn a_page_let_go_before_it_is_looked_at_is_not_held_that_one_time_and_a_new_lot_holds_it_again() -> Tested {
    let fake = Arc::new(ReaderFake::with(1));
    let page = fake.page("quay.pdf", 1, PageLot::Held(whole("marl")))?;
    let (crop, models) = (|| CropAsked { task: DecoderTask::Text, picture: page.clone() }, looker(&fake));
    let held = || -> Result<bool, WorkerFault> {
        models.outliner.outline(vec![page.clone()])?.finish()?;
        let held = models.reader.write(crop()).err() == Some(WorkerFault::Crowded);
        fake.let_go("quay.pdf", 1);
        assert_eq!(models.reader.write(crop())?.finish()?, whole("marl"));
        Ok(held)
    };
    fake.let_go("quay.pdf", 1);
    assert_eq!(read_through(&looker(&fake), &page), Ok(whole("marl")));
    assert!(held()?, "one letting go is for one look");
    fake.let_go("quay.pdf", 1);
    fake.page("quay.pdf", 1, PageLot::Held(whole("marl")))?;
    assert!(held()?, "a new lot forgets the letting go before it");
    Ok(())
}

#[test]
fn a_silent_page_is_answered_only_when_its_reader_is_ended() -> Tested {
    let fake = Arc::new(ReaderFake::with(1));
    let page = fake.page("quay.pdf", 1, PageLot::Silent)?;
    let (crop, models) = (|| CropAsked { task: DecoderTask::Text, picture: page.clone() }, looker(&fake));
    models.outliner.outline(vec![page.clone()])?.finish()?;
    fake.let_go("quay.pdf", 1);
    assert_eq!(models.reader.write(crop()).err(), Some(WorkerFault::Crowded));
    fake.end();
    assert_eq!(models.reader.write(crop())?.finish(), Err(WorkerFault::Ended(READER_GONE.to_owned())));
    assert!(outliner(&fake).standing().roomy);
    Ok(())
}

#[test]
fn a_page_of_no_file_is_refused_unless_strangers_are_read_and_a_figure_is_read_as_told() -> Tested {
    let fake = Arc::new(ReaderFake::with(2));
    let unknown = read_through(&looker(&fake), &pictured("pier.pdf", 1)?);
    assert_eq!(unknown, Err(WorkerFault::Refused("the fake reader knows no such page".to_owned())));
    fake.stranger(PageLot::Read(whole("anyone")));
    assert_eq!(read_through(&looker(&fake), &pictured("pier.pdf", 1)?)?, whole("anyone"));
    let name = figure_name("quay.pdf", 3, 1);
    describe_figure(&fake, name.clone(), PageLot::Read(whole("a chart")));
    assert_eq!(read_through(&looker(&fake), &shown_as(&name)?)?, whole("a chart"));
    Ok(())
}

#[test]
fn the_regions_a_test_gives_are_outlined_and_their_crops_read() -> Tested {
    let fake = Arc::new(ReaderFake::with(1));
    let region = OutlinedRegion {
        label: "text".to_owned(),
        corners: [0.0, 0.0, 4.0, 0.0, 4.0, 4.0, 0.0, 4.0],
        text: "by the layout".to_owned(),
        owed: None,
    };
    fake.regions("quay.pdf page 1", vec![region.clone()]);
    let outlined = outliner(&fake).outline(vec![pictured("quay.pdf", 1)?])?.finish()?;
    assert_eq!(outlined, [vec![region]]);
    assert_eq!(read_through(&looker(&fake), &pictured("quay.pdf", 1)?)?, whole("by the layout"));
    Ok(())
}

#[test]
fn a_recall_begun_is_told_to_the_model_lent_on_it_until_it_ends() {
    let line = Arc::new(LineRecall::default());
    let lent = lent_on(&line, Arc::new(7_u8));
    assert_eq!((lent.recalled(), line.heeded()), (None, false));
    line.begin("a sync was asked for");
    assert_eq!(lent.recalled().map(|recalled| recalled.said).as_deref(), Some("a sync was asked for"));
    line.end();
    assert_eq!((lent.recalled(), line.heeded()), (None, true));
}

#[test]
fn a_page_that_ends_its_reader_once_ends_it_at_its_words_too_and_is_written_when_asked_again() -> Tested {
    let fake = Arc::new(ReaderFake::with(1));
    let picture = fake.page("quay.pdf", 1, PageLot::EndsOnce(whole("flint")))?;
    let asked = || CropAsked { task: DecoderTask::Text, picture: picture.clone() };
    let gone = Some(Err(WorkerFault::Ended(READER_GONE.to_owned())));
    assert_eq!([fake.written(&asked()), fake.written(&asked())], [gone, Some(Ok(whole("flint")))]);
    Ok(())
}
