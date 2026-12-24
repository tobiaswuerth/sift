use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::wire::{Damaged, Writer};
use sift_proto::message::{MOST_TIMING_SHAPES, Message, Model, ModelWork, Timing, TimingShape};

type Tested = Result<(), Box<dyn std::error::Error>>;

fn describe() -> Model {
    Model {
        front: ContentHash::of(b"front"),
        weights: ContentHash::of(b"weights"),
        width: 3,
        most_tokens: 512,
        most_rows: 64,
        work: ModelWork::Embeds,
        device: "cpu".to_owned(),
        timing: Timing::default(),
    }
}

fn write_untimed(writer: &mut Writer, model: &Model) {
    writer.byte(2);
    writer.raw(model.front.bytes());
    writer.raw(model.weights.bytes());
    writer.number(u64::from(model.width));
    writer.number(u64::from(model.most_tokens));
    writer.number(u64::from(model.most_rows));
    writer.byte(0);
    writer.text(&model.device);
}

#[test]
fn a_ready_always_says_how_many_shapes_were_timed_and_one_that_does_not_is_refused() -> Tested {
    let base = describe();
    let mut writer = Writer::default();
    write_untimed(&mut writer, &base);
    let untold = writer.finish();
    assert_eq!(Message::decode(&untold), Err(Damaged));
    assert_eq!(Message::decode(&[untold, vec![0]].concat())?, Message::Ready(base.clone()));
    let shapes =
        vec![TimingShape { rows: 1, tokens: 4, micros: 1_000 }, TimingShape { rows: 4, tokens: 4, micros: 5_000 }];
    let timed = Message::Ready(Model { timing: Timing { shapes }, ..base });
    assert_eq!(Message::decode(&timed.encode())?, timed);
    Ok(())
}

#[test]
fn a_timing_table_estimates_between_and_beyond_its_shapes() {
    let timing = Timing {
        shapes: vec![
            TimingShape { rows: 1, tokens: 4, micros: 1_000 },
            TimingShape { rows: 4, tokens: 4, micros: 5_000 },
        ],
    };
    assert_eq!(timing.estimate(0, 4), None);
    assert_eq!(timing.estimate(1, 0), None);
    assert_eq!(timing.estimate(1, 1), Some(Duration::from_micros(1_000)));
    assert_eq!(timing.estimate(1, 4), Some(Duration::from_micros(1_000)));
    assert_eq!(timing.estimate(2, 4), Some(Duration::from_micros(2_333)));
    assert_eq!(timing.estimate(4, 4), Some(Duration::from_micros(5_000)));
    assert_eq!(timing.estimate(8, 4), Some(Duration::from_micros(10_000)));
    assert_eq!(Timing::default().estimate(1, 4), None);
    let backwards = Timing {
        shapes: vec![
            TimingShape { rows: 1, tokens: 4, micros: 5_000 },
            TimingShape { rows: 4, tokens: 4, micros: 1_000 },
        ],
    };
    assert_eq!(backwards.estimate(2, 4), Some(Duration::from_micros(5_000)));
    let ignored = Timing {
        shapes: vec![
            TimingShape { rows: 0, tokens: 4, micros: 1_000 },
            TimingShape { rows: 2, tokens: 2, micros: 200 },
        ],
    };
    assert_eq!(ignored.estimate(1, 1), Some(Duration::from_micros(200)));
    for zero in [
        TimingShape { rows: 0, tokens: 1, micros: 900 },
        TimingShape { rows: 1, tokens: 0, micros: 900 },
        TimingShape { rows: 1, tokens: 1, micros: 0 },
    ] {
        let beside = Timing { shapes: vec![zero, TimingShape { rows: 2, tokens: 2, micros: 200 }] };
        assert_eq!(beside.estimate(1, 1), Some(Duration::from_micros(200)), "{zero:?}");
    }
}

#[test]
fn a_timing_table_beyond_its_bound_or_with_a_zero_shape_is_refused() {
    let model = describe();
    assert_eq!(MOST_TIMING_SHAPES, 64);
    let timed = |count: usize| {
        let shapes = vec![TimingShape { rows: 1, tokens: 1, micros: 1 }; count];
        Message::Ready(Model { timing: Timing { shapes }, ..model.clone() })
    };
    assert_eq!(Message::decode(&timed(MOST_TIMING_SHAPES).encode()), Ok(timed(MOST_TIMING_SHAPES)));
    assert_eq!(Message::decode(&timed(MOST_TIMING_SHAPES + 1).encode()), Err(Damaged));
    for shape in [(0_u32, 1_u32, 1_u32), (1, 0, 1), (1, 1, 0)] {
        let mut writer = Writer::default();
        write_untimed(&mut writer, &model);
        writer.number(1);
        writer.number(u64::from(shape.0));
        writer.number(u64::from(shape.1));
        writer.number(u64::from(shape.2));
        assert_eq!(Message::decode(&writer.finish()), Err(Damaged), "shape {shape:?}");
    }
}

#[test]
fn an_estimate_does_not_fall_as_the_area_grows_past_two_shapes_of_one_area() {
    let shape = |rows, tokens, micros| TimingShape { rows, tokens, micros };
    let timing = Timing { shapes: vec![shape(1, 64, 1_000), shape(8, 8, 100), shape(32, 8, 1_000)] };
    assert_eq!(timing.estimate(1, 64), Some(Duration::from_micros(1_000)));
    assert_eq!(timing.estimate(1, 65), Some(Duration::from_micros(1_000)));
    let turned = Timing { shapes: vec![shape(8, 8, 100), shape(1, 64, 1_000), shape(32, 8, 1_000)] };
    assert_eq!(turned.estimate(1, 65), Some(Duration::from_micros(1_000)));
}

#[test]
fn an_estimate_at_a_timed_area_is_its_own_time_and_below_the_first_the_slower_of_two_of_one_area() {
    let shape = |rows, tokens, micros| TimingShape { rows, tokens, micros };
    let falling = Timing { shapes: vec![shape(1, 4, 5_000), shape(4, 4, 1_000)] };
    assert_eq!(falling.estimate(4, 4), Some(Duration::from_micros(1_000)));
    assert_eq!(falling.estimate(1, 5), Some(Duration::from_micros(5_000)));
    let twice = Timing { shapes: vec![shape(8, 8, 100), shape(1, 64, 1_000)] };
    assert_eq!(twice.estimate(1, 1), Some(Duration::from_micros(1_000)));
}
