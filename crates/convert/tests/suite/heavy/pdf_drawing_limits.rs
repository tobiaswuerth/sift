use crate::office::Tested;
use crate::pdf_drawing_limits::OVERPAINTED;
use crate::pdf_drawing_limits::assert_refused;
use crate::pdf_drawing_limits::drawn;
use crate::pdf_drawing_limits::painted;

#[test]
fn a_shape_counts_by_the_part_its_clip_lets_through() -> Tested<()> {
    let clipped = |clip: &str, steps: usize| format!("q {clip} 0 0 612 792 re f Q\n").repeat(steps);
    assert_eq!(drawn(painted(&clipped("0 0 612 8 re W n", 50_000)))?.height, 154);
    assert_eq!(drawn(painted(&clipped("0 0 612 400 re W n 0 392 612 400 re W n", 50_000)))?.height, 154);
    assert_eq!(drawn(painted(&clipped("700 0 50 50 re W n", 5_000)))?.height, 154);
    assert_refused(painted(&clipped("-10 -10 700 900 re W n", 1_025)), OVERPAINTED)
}
