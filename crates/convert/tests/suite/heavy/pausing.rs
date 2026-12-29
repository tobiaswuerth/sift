use crate::office::Tested;
use crate::pausing::PASSED_AT_ONCE;
use crate::pausing::Pack;
use crate::pausing::assert_signs_over_a_film;
use crate::pausing::signs;
use crate::tarred_kit::file;
use crate::tarred_kit::tar;

const HEADS_AT_ONCE: usize = 1 << 15;

#[test]
fn a_tar_that_passes_over_a_large_file_gives_a_sign_of_life_at_every_sixteen_mebibytes() -> Tested<()> {
    assert_signs_over_a_film(PASSED_AT_ONCE * 3, 3)
}

#[test]
fn a_tar_that_passes_over_one_byte_more_than_three_times_sixteen_mebibytes_gives_four_signs_of_life() -> Tested<()> {
    assert_signs_over_a_film(PASSED_AT_ONCE * 3 + 1, 4)
}

#[test]
fn a_tar_of_very_many_empty_files_gives_a_sign_of_life_after_every_32768_of_them() -> Tested<()> {
    let cases = [(HEADS_AT_ONCE - 1, 0), (HEADS_AT_ONCE, 1), (HEADS_AT_ONCE * 2 - 1, 1), (HEADS_AT_ONCE * 2, 2)];
    for (count, expected) in cases {
        let bytes = tar(&[file("x.bin", b"").repeat(count)]);
        assert_eq!(signs(&Pack { name: "pack.tar", bytes })?, expected, "{count}");
    }
    Ok(())
}
