use sift_index::cluster::dot;
use sift_testkit::seeded::Seeded;

use crate::rig::Tested;

const WIDTHS: [usize; 14] = [0, 1, 8, 16, 20, 31, 32, 33, 64, 128, 256, 512, 768, 1_024];

fn plain(one: &[u8], other: &[u8]) -> i64 {
    one.iter()
        .zip(other)
        .map(|(left, right)| i64::from(left.cast_signed()).saturating_mul(i64::from(right.cast_signed())))
        .sum()
}

#[test]
fn the_product_of_two_codes_is_the_plain_sum_at_every_width() -> Tested {
    let mut seeded = Seeded::new(783);
    let mut drawn = |width: usize| -> Result<Vec<u8>, std::num::TryFromIntError> {
        (0..width).map(|_| u8::try_from(seeded.below(256))).collect()
    };
    for width in WIDTHS {
        for _ in 0..20 {
            let (one, other) = (drawn(width)?, drawn(width)?);
            assert_eq!(i64::from(dot(&one, &other)), plain(&one, &other), "width {width}");
        }
    }
    let (longer, shorter) = (drawn(100)?, drawn(70)?);
    let shared = plain(&longer, &shorter);
    assert_eq!([dot(&longer, &shorter), dot(&shorter, &longer)].map(i64::from), [shared, shared]);
    Ok(())
}

#[test]
fn the_product_of_two_codes_holds_when_every_value_is_the_least_or_the_largest() {
    let (least, largest) = ((-128_i8).cast_unsigned(), 127_i8.cast_unsigned());
    for width in WIDTHS {
        for (one, other) in [(least, least), (least, largest), (largest, largest)] {
            let (left, right) = (vec![one; width], vec![other; width]);
            assert_eq!(i64::from(dot(&left, &right)), plain(&left, &right), "width {width}: {one} by {other}");
        }
    }
}
