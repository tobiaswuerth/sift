use sift_core::secret::same;
use sift_testkit::seeded::Seeded;

#[test]
fn texts_are_the_same_only_when_every_byte_and_the_length_agree() {
    let cases = [
        ("s3cret", "s3cret", true),
        ("", "", true),
        ("\u{fc}ber \u{1f600}", "\u{fc}ber \u{1f600}", true),
        ("s3cret", "s3cre", false),
        ("s3cre", "s3cret", false),
        ("s3cret", "S3cret", false),
        ("s3cret", "s3creT", false),
        ("", "s", false),
        ("s", "", false),
        ("s3cret", "s3cret\0", false),
        ("ab", "ba", false),
        ("abab", "baba", false),
    ];
    for (one, other, wanted) in cases {
        assert_eq!(same(one, other), wanted, "{one:?} {other:?}");
    }
}

#[test]
fn the_comparison_agrees_with_plain_equality_on_random_texts() {
    let mut seeded = Seeded::new(31);
    for _ in 0..500 {
        let (count, copied, other_count) = (seeded.below(3), seeded.below(2) == 0, seeded.below(3));
        let one = seeded.words(count);
        let other = if copied { one.clone() } else { seeded.words(other_count) };
        assert_eq!(same(&one, &other), one == other, "{one:?} {other:?}");
    }
}
