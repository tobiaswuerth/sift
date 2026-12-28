use sift_encode::CallShape;
use sift_sync::control::{CallCut, Controlled, Judged, Unasked, vouched};
use sift_testkit::seeded::Seeded;

const CASES: u64 = 2_000;
const CONTROL_TOKEN: u32 = 0;
const WIDEST_ROWS: u64 = 6;
const LONGEST_ROW: u64 = 7;
const LARGEST_SIZE: u64 = 24;

struct Drawn {
    rows: Vec<Vec<u32>>,
    control: Option<Vec<u32>>,
}

fn small(seeded: &mut Seeded, below: u64) -> u32 {
    u32::try_from(seeded.below(below)).unwrap_or(0)
}

fn row(seeded: &mut Seeded, name: u32) -> Vec<u32> {
    let length = small(seeded, LONGEST_ROW).saturating_add(1);
    std::iter::repeat_n(name, usize::try_from(length).unwrap_or(1)).collect()
}

fn drawn(seeded: &mut Seeded) -> Drawn {
    let count = small(seeded, 20);
    let rows = (1..=count).map(|name| row(seeded, name)).collect();
    let control = (small(seeded, 2) == 1).then(|| row(seeded, CONTROL_TOKEN));
    Drawn { rows, control }
}

fn shape(seeded: &mut Seeded) -> CallShape {
    let size = seeded.below(LARGEST_SIZE);
    CallShape { size, rows: small(seeded, WIDEST_ROWS) }
}

fn assert_admitted(shape: CallShape, call: &Controlled) {
    let longest = call.rows.iter().map(Vec::len).max().unwrap_or(0);
    assert!(!call.rows.is_empty() && shape.admits(call.rows.len(), longest), "{shape:?} refuses {:?}", call.rows);
}

fn cut_to_the_end(seeded: &mut Seeded, drawn: &Drawn) -> Vec<Controlled> {
    let mut unasked = Unasked::new(drawn.rows.clone(), drawn.control.clone());
    let mut calls = Vec::new();
    while !unasked.is_empty() && calls.len() <= drawn.rows.len().saturating_mul(2) {
        let shape = shape(seeded);
        let call = unasked.call(shape);
        assert_admitted(shape, &call);
        unasked.pass(call.cut);
        calls.push(call);
    }
    assert!(unasked.is_empty(), "rows are still unasked after {calls:?}");
    calls
}

fn own(call: &Controlled) -> &[Vec<u32>] {
    call.rows.get(..call.cut.kept).unwrap_or_default()
}

fn assert_vouched(calls: &[Controlled], control: &[u32]) {
    for (place, call) in calls.iter().enumerate() {
        let beside: Vec<Vec<u32>> = call.rows.iter().skip(call.cut.kept).cloned().collect();
        if call.cut.vouched {
            assert_eq!(beside, [control.to_vec()], "call {place} of {calls:?}");
            continue;
        }
        assert_eq!((call.cut.kept, beside.len()), (1, 0), "call {place} of {calls:?}");
        let next = calls.get(place.saturating_add(1)).map(|next| (next.cut, next.rows.clone()));
        let alone = (CallCut { kept: 0, vouched: true }, vec![control.to_vec()]);
        assert_eq!(next, Some(alone), "call {place} of {calls:?}");
    }
}

#[test]
fn whatever_shapes_follow_each_other_every_row_is_sent_once_in_order_and_every_call_is_admitted() {
    let mut seeded = Seeded::new(14);
    let (mut alone_before_control, mut shared) = (0_u64, 0_u64);
    for case in 0..CASES {
        let drawn = drawn(&mut seeded);
        let calls = cut_to_the_end(&mut seeded, &drawn);
        let sent: Vec<Vec<u32>> = calls.iter().flat_map(|call| own(call).to_vec()).collect();
        assert_eq!(sent, drawn.rows, "case {case}");
        if let Some(control) = &drawn.control {
            assert_vouched(&calls, control);
        } else {
            let cuts: Vec<CallCut> = calls.iter().map(|call| call.cut).collect();
            let bare = |call: &Controlled| CallCut { kept: call.rows.len(), vouched: false };
            assert_eq!(cuts, calls.iter().map(bare).collect::<Vec<CallCut>>(), "case {case}");
        }
        for call in &calls {
            alone_before_control =
                alone_before_control.saturating_add(u64::from(drawn.control.is_some() && !call.cut.vouched));
            shared = shared.saturating_add(u64::from(call.cut.vouched && call.cut.kept > 1));
        }
    }
    assert!(alone_before_control > CASES / 4 && shared > CASES / 4, "{alone_before_control} {shared}");
}

#[test]
fn nothing_to_send_is_empty_from_the_start_and_a_row_longer_than_any_shape_goes_alone() {
    let shape = CallShape { size: 1, rows: 1 };
    assert!(Unasked::new(Vec::new(), None).is_empty());
    assert!(Unasked::new(Vec::new(), Some(vec![CONTROL_TOKEN])).is_empty());
    let mut unasked = Unasked::new(vec![vec![1; 9]], Some(vec![CONTROL_TOKEN]));
    let first = unasked.call(shape);
    assert_eq!(first, Controlled { rows: vec![vec![1; 9]], cut: CallCut { kept: 1, vouched: false } });
    unasked.pass(first.cut);
    assert_eq!([unasked.is_empty()], [false], "the control is still owed");
    let second = unasked.call(shape);
    assert_eq!(second, Controlled { rows: vec![vec![CONTROL_TOKEN]], cut: CallCut { kept: 0, vouched: true } });
    unasked.pass(second.cut);
    assert!(unasked.is_empty());
}

#[test]
fn the_answers_are_those_of_the_rows_and_are_refused_where_a_control_is_missing_or_unsound() {
    let sound = |first: f32| Some(vec![first, 0.5]);
    let rows: Vec<Judged> = vec![sound(1.0), None, sound(-1.0)];
    let with = |controls: &[Judged]| rows.iter().chain(controls).cloned().collect::<Vec<Judged>>();
    assert_eq!(vouched(with(&[sound(0.25)]), 3, 2), Some(rows.clone()));
    assert_eq!(vouched(with(&[]), 3, 2), Some(rows.clone()));
    assert_eq!(vouched(vec![sound(0.25)], 0, 2), Some(Vec::new()));
    assert_eq!(vouched(with(&[]), 4, 2), None);
    assert_eq!(vouched(with(&[None]), 3, 2), None);
    assert_eq!(vouched(with(&[Some(vec![0.0, 0.0])]), 3, 2), None);
    assert_eq!(vouched(with(&[Some(vec![0.0, 1.0])]), 3, 1), None);
    assert_eq!(vouched(with(&[sound(0.25), None]), 3, 2), None);
}
