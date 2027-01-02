use std::time::Duration;

use sift_model::priced::ModelPriced;
use sift_proto::worker::ModelKind;

use crate::parts::Tested;
use crate::priced::{BUILT, CARD_GRAPH, ROWED, Shelf, reckoned};

const READ_IN_A_MILLISECOND: usize = 268_436;

pub(crate) fn longest_load(priced: &ModelPriced) -> Option<Duration> {
    priced.forms.iter().map(|form| form.load).max()
}

pub(crate) fn read_for(milliseconds: usize) -> Vec<u8> {
    vec![0; READ_IN_A_MILLISECOND.saturating_mul(milliseconds)]
}

const fn guessed(milliseconds: u64) -> Duration {
    Duration::from_secs(4).saturating_add(Duration::from_millis(milliseconds))
}

#[test]
fn a_load_on_a_card_is_guessed_the_time_to_read_its_longest_plan_and_not_what_the_engine_holds() -> Tested {
    for (kind, purpose) in ROWED {
        let shelf = Shelf::new();
        for (rows, milliseconds) in [(4, 3), (16, 2)] {
            shelf.built(rows)?;
            shelf.lay(&format!("engines/{BUILT}/{rows}x4096/engine.plan"), &read_for(milliseconds))?;
        }
        let priced = shelf.carded(kind)?;
        let held: Vec<u64> = priced.forms.iter().map(|form| form.bytes).collect();
        let wanted = (vec![reckoned(4, purpose), reckoned(16, purpose)], Some(guessed(3)));
        assert_eq!((held, longest_load(&priced)), wanted);
    }
    Ok(())
}

#[test]
fn a_load_on_the_processor_is_guessed_the_time_to_read_the_weights_of_its_graph() -> Tested {
    let shelf = Shelf::new();
    shelf.lay(CARD_GRAPH, &read_for(9))?;
    shelf.lay("graphs.cpu/weights.safetensors", &read_for(100))?;
    assert_eq!(longest_load(&shelf.bare(ModelKind::Embedding, 8, 4)?), Some(guessed(100)));
    Ok(())
}

#[test]
fn a_load_of_the_prepared_form_is_guessed_the_time_to_read_the_weights_of_the_cards_graph() -> Tested {
    let shelf = Shelf::new();
    shelf.built(4)?;
    shelf.lay(&format!("engines/{BUILT}/4x4096/engine.plan"), &read_for(3))?;
    shelf.lay(CARD_GRAPH, &read_for(7))?;
    let loads = [shelf.carded(ModelKind::Embedding)?, shelf.readied(ModelKind::Embedding)?];
    assert_eq!(loads.map(|priced| longest_load(&priced)), [Some(guessed(3)), Some(guessed(7))]);
    Ok(())
}

#[test]
fn each_kind_of_model_is_guessed_its_own_load_time() -> Tested {
    let loads = [
        (ModelKind::Embedding, 4),
        (ModelKind::Ranking, 4),
        (ModelKind::Layout, 6),
        (ModelKind::Lines, 6),
        (ModelKind::Reading, 10),
        (ModelKind::Describing, 15),
    ];
    for (kind, seconds) in loads {
        let shelf = Shelf::new();
        shelf.lay("graphs.cpu/model.onnx", b"g")?;
        assert_eq!(longest_load(&shelf.bare(kind, 1, 1)?), Some(Duration::from_secs(seconds)));
    }
    Ok(())
}
