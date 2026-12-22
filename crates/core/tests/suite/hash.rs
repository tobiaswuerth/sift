use sift_core::hash::{ContentHash, Hashing, checksum};
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn hashing_pieces_equals_hashing_the_whole() -> Tested {
    let mut seeded = Seeded::new(11);
    for size in [0_usize, 1, 63, 64, 1025, 5000] {
        let whole = seeded.bytes(size);
        let mut hashing = Hashing::default();
        let mut rest = whole.as_slice();
        while !rest.is_empty() {
            let cut = usize::try_from(seeded.below(300))?.min(rest.len());
            let (piece, later) = rest.split_at(cut);
            hashing.add(piece);
            rest = later;
        }
        assert_eq!(hashing.done(), ContentHash::of(&whole), "size {size}");
    }
    Ok(())
}

#[test]
fn nothing_added_hashes_like_empty_bytes_and_done_can_be_asked_twice() {
    let mut hashing = Hashing::default();
    assert_eq!(hashing.done(), ContentHash::of(b""));
    hashing.add(b"abc");
    assert_eq!(hashing.done(), hashing.done());
    assert_ne!(hashing.done(), ContentHash::of(b""));
}

#[test]
fn a_hash_shows_as_sixty_four_lowercase_hex_digits_and_keeps_its_bytes() {
    let hash = ContentHash::of(b"quartz");
    let shown = hash.to_string();
    assert_eq!(shown.len(), 64);
    assert!(shown.chars().all(|digit| digit.is_ascii_digit() || ('a'..='f').contains(&digit)));
    assert_eq!(format!("{hash:?}"), shown);
    assert_eq!(ContentHash::from_bytes(*hash.bytes()), hash);
    assert_ne!(ContentHash::of(b"quartz"), ContentHash::of(b"quartz "));
}

#[test]
fn a_checksum_differs_for_different_bytes_and_agrees_for_the_same() {
    assert_eq!(checksum(b"amber"), checksum(b"amber"));
    assert_ne!(checksum(b"amber"), checksum(b"ambeR"));
    assert_ne!(checksum(b""), checksum(b"\0"));
}

#[test]
fn the_short_form_is_the_first_sixteen_bytes_read_little_endian() {
    let hash = ContentHash::of(b"abc");
    let head = hash.bytes().first_chunk::<16>().copied().unwrap_or_default();
    assert_eq!(hash.short(), u128::from_le_bytes(head));
    assert_eq!(ContentHash::default().short(), 0);
}

#[test]
fn a_hash_is_read_back_from_what_it_prints_in_either_case_and_nothing_else_is_a_hash() {
    let hash = ContentHash::of(b"amber cedar");
    let printed = hash.to_string();
    assert_eq!(printed.len(), 64);
    assert_eq!(ContentHash::parsed(&printed), Some(hash));
    assert_eq!(ContentHash::parsed(&printed.to_uppercase()), Some(hash));
    let first = ContentHash::from_bytes([0x1f; 32]);
    assert_eq!(ContentHash::parsed(&"1f".repeat(32)), Some(first));
    assert_ne!(ContentHash::parsed(&"f1".repeat(32)), Some(first));
    let (short, long) = (printed.get(1..).unwrap_or_default(), format!("{printed}0"));
    for written in ["", "ab", short, long.as_str(), &"g".repeat(64), &"\u{e9}".repeat(64), &" ".repeat(64)] {
        assert_eq!(ContentHash::parsed(written), None, "{written:?}");
    }
}
