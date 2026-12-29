use std::panic::resume_unwind;

use sift_core::wire::Writer;
use sift_index::frames::sealed;
use sift_proto::readout::write_readouts;
use sift_store::failure::Failure;
use sift_store::hold_layer::HoldLayerWriter;
use sift_store::holds::{DocumentTaken, NewHold, taken_from};
use sift_store::manifest::{HeldLayer, Manifest};
use sift_testkit::drawer::DrawLot;
use sift_testkit::held::put_holds;
use sift_testkit::memory::fail_a_read;

use crate::nested::Tested;
use crate::reading_rig::{ReadingRig, all, back, failed, held, listed, reading_rig, restarted, sum, texts, texts_of};

const BROKE: &str = "the reading of pages stopped on an internal error: sync again";

fn scanned(pages: u32) -> Tested<ReadingRig> {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", pages)?;
    Ok(rig)
}

#[test]
fn a_drawer_that_breaks_ends_the_reading_with_that_reason_and_the_next_sync_reads_the_scan() -> Tested {
    let rig = scanned(2)?;
    rig.drawer.at_page("a.aa", 1, Box::new(|| resume_unwind(Box::new("a page that breaks the drawer"))));
    let report = rig.read()?;
    assert_eq!((report.reading.ended, report.reading.held), (Some(failed(BROKE)), back(1, 2)));
    assert_eq!((rig.read()?.reading.entered, texts(&rig, "a.aa")?), (all(2), texts_of("a.aa", 1..=2)));
    Ok(())
}

#[test]
fn a_store_whose_refused_pages_cannot_be_read_fails_the_sync_before_it_lists_a_file() -> Tested {
    let rig = scanned(1)?;
    rig.drawer.page("a.aa", 1, DrawLot::Undrawn("is damaged".to_owned()));
    rig.read()?;
    let cold = restarted(rig)?;
    let late = Failure::Late("the disk".into());
    fail_a_read(&cold.kit.files.faults, "pages/", late.clone());
    assert_eq!(cold.read().err().map(|failure| failure.to_string()), Some(late.to_string()));
    Ok(())
}

#[test]
fn a_held_document_whose_converted_text_is_none_fails_the_sync_as_a_damaged_file_of_the_store() -> Tested {
    let gone = ReadingRig { unread: Some("the model is gone".to_owned()), ..scanned(1)? };
    gone.read()?;
    let rig = ReadingRig { unread: None, ..gone };
    let (io, turn) = (rig.kit.collection.working(), rig.kit.collection.turn());
    let snapshot = turn.snapshot();
    let path = snapshot.holds().get(io, "a.aa")?.ok_or("a held path")?;
    let mut writer = Writer::default();
    write_readouts(&mut writer, &[]);
    let converted = sealed(&writer.finish())?;
    let DocumentTaken { document, pages } = taken_from(io, snapshot.holds(), &path.content)?;
    let hold = NewHold { document, pages, converted };
    let id = rig.kit.collection.fresh();
    let enter = |layer: &mut HoldLayerWriter<'_>| layer.hold(&hold);
    let layer = put_holds(rig.kit.files.as_ref(), rig.kit.collection.folder(), id, io.deadline, enter)?;
    let now = snapshot.manifest().clone();
    let holds = now.holds.iter().copied().chain([HeldLayer { layer, standing: 1 }]).collect();
    turn.publish(Manifest { holds, ..now })?;
    assert_eq!((listed(&rig), held(&rig)?), (sum(1, 1), vec!["a.aa".to_owned()]));
    let failure = rig.read().err().map_or_default(|failure| failure.to_string());
    assert!(failure.contains(&format!("{id} is damaged")), "{failure}");
    Ok(())
}
