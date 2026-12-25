use std::sync::Arc;

use sift_infer::session::sparing::GpuRoom;
use sift_model::formula::Purpose;
use sift_model::libraries::ModelRoute;
use sift_model::rung::Rung;
use sift_proto::message::Message;
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::binary::{hello, run};
use crate::rig::{model, model_folder};
use crate::routes::{refusals, sized_at};
use crate::session::{embedding, refusal, runtime};

const GIBIBYTE: u64 = 1 << 30;

pub(crate) fn alone(free: impl Fn() -> Option<u64> + Send + Sync + 'static) -> GpuRoom {
    GpuRoom { free: Arc::new(free), spared: 0 }
}

#[test]
fn an_engine_that_leaves_room_for_the_other_models_comes_first_and_where_none_does_the_smallest() -> Tested {
    let fixture = embedding()?;
    [4, 32, 64, 16].into_iter().try_for_each(|rows| sized_at(&fixture, rows))?;
    let needs = |rows: u32| Rung { rows, tokens: fixture.package.formula().longest_row() }.needs(Purpose::Embedding);
    let free = needs(32).saturating_add(GIBIBYTE);
    let tried = |spared: u64| -> Result<Vec<(u32, bool)>, Box<dyn std::error::Error>> {
        let halves = [spared / 2, spared.div_ceil(2)];
        let room = halves.iter().fold(alone(move || Some(free)), |room, half| room.beside(*half));
        let sparing = runtime()?.roomed(room);
        Ok(refusals(&refusal(sparing.session(&fixture.package, ModelRoute::TensorRt))?))
    };
    let usual = [(32, false), (16, false), (4, false), (64, true)];
    let smaller = [(16, false), (4, false), (64, true), (32, false)];
    let smallest = [(64, true), (4, false), (16, false), (32, false)];
    assert_eq!(tried(0)?, usual);
    let step = needs(32).saturating_sub(needs(16));
    assert_eq!([tried(1)?, tried(step)?], [smaller, smaller]);
    assert_eq!(tried(step.saturating_add(1))?, [(4, false), (64, true), (16, false), (32, false)]);
    assert_eq!([tried(free)?, tried(u64::MAX)?], [smallest, smallest]);
    let full = alone(|| None).beside(u64::MAX).beside(1);
    assert_eq!(full.spared, u64::MAX);
    Ok(())
}

#[test]
fn a_worker_is_told_in_bytes_what_to_leave_free() -> Tested {
    let (folder, package, _) = model(TinyModel::Qwen3)?;
    let given = |spare: &str| run(&model_folder(&folder, &package), &["--spare", spare], &[hello(""), Message::Bye]);
    let most = given(&u64::MAX.to_string())?;
    assert!(matches!(most.messages.as_slice(), [Message::Ready(_)]), "{}", most.errors);
    let odd = given("4GB")?;
    assert_eq!((odd.code, odd.messages), (Some(2), Vec::new()));
    assert!(odd.errors.contains("invalid value '4GB' for '--spare <BYTES>'"), "{}", odd.errors);
    Ok(())
}
