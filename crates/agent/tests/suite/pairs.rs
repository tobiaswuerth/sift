use sift_plan::hosting::{DevicePlace, MOST_HOSTED};
use sift_proto::asks::EngineAsk;
use sift_proto::worker::ModelKind;

use crate::floats::{Lying, Shelf, formed, lay, prepared, tariff};
use crate::rig::{GIB, device, joined_with, package};

const PAIRS: u8 = 30;
const CARDS: u32 = 40;

#[test]
fn pairs_that_share_no_form_take_no_place_in_the_planner_from_a_model_that_can_be_loaded() {
    let hostings = usize::try_from(CARDS).unwrap_or(0) * usize::from(PAIRS);
    assert_eq!(hostings.cmp(&MOST_HOSTED), std::cmp::Ordering::Greater);
    let shelf = Shelf::default();
    let cards = (0..CARDS).map(|number| device(DevicePlace::Card(number), GIB, GIB)).collect();
    let mut rig = joined_with(cards, tariff(&shelf));
    for number in 0..PAIRS {
        let (layout, lines) = (package(number, ModelKind::Layout), package(number + PAIRS, ModelKind::Lines));
        lay(&shelf, &layout, Lying::Prepared);
        lay(&shelf, &lines, Lying::Engine);
        rig.ask(1, EngineAsk::Uses { model: number.into(), package: layout, beside: Some(lines) });
    }
    let reading = u8::MAX;
    rig.uses(1, reading.into(), &package(reading, ModelKind::Reading));
    let forms: Vec<_> = formed(&rig.sought(1, &[reading.into()])).into_iter().map(|(_, form)| form).collect();
    assert_eq!(forms, [prepared()]);
}
