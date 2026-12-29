use sift_core::held::locked;
use sift_core::num::at;
use sift_core::page::DecoderTask;
use sift_encode::{LinkLost, WorkerFault};
use sift_proto::calls::OutlinedRegion;
use sift_proto::page::PIXEL_BYTES;
use sift_testkit::drawer::{DrawLot, SHADE};
use sift_testkit::reader::{PageLot, STRANGER, whole};

use crate::nested::Tested;
use crate::reading_rig::{all, reading_rig, refusals};

const SIDES: [u8; 4] = [8, 9, 10, 11];

fn square(side: u8) -> [f32; 8] {
    let side = f32::from(side);
    [0.0, 0.0, side, 0.0, side, side, 0.0, side]
}

fn lost(link: u64) -> WorkerFault {
    WorkerFault::Lost(LinkLost { agent: "far.example:7".to_owned(), link })
}

#[test]
fn a_page_of_which_each_part_was_lost_once_with_answers_between_is_read_and_not_given_up() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 2)?;
    rig.drawer.page("a.aa", 1, DrawLot::Large);
    let region = |side| OutlinedRegion {
        label: "text".to_owned(),
        corners: square(side),
        text: String::new(),
        owed: Some(DecoderTask::Text),
    };
    rig.line.fake().stranger(PageLot::Read(whole("part")));
    rig.line.fake().regions(STRANGER, SIDES.map(region).to_vec());
    for (link, side) in (1..).zip(SIDES).skip(1) {
        let others = usize::from(side) * usize::from(side) * at(PIXEL_BYTES) - 1;
        let part = [vec![1], vec![SHADE; others]].concat();
        locked(&rig.line.decoder.turned_at).insert(part, vec![lost(link)]);
    }
    let told = rig.read()?;
    assert_eq!((told.reading.entered, told.reading.ended, told.restarts), (all(2), None, 3));
    assert_eq!((refusals(&rig, "a.aa")?, locked(&rig.page_losses).clone()), (Vec::new(), Vec::new()));
    Ok(())
}
