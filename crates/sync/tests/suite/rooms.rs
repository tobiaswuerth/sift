use sift_sync::{ROOMS, SEGMENT_BYTES};

#[test]
fn the_shipped_rooms_match_the_bounds_for_each_stage() {
    assert_eq!(ROOMS, [1 << 12, 1 << 8, 1 << 16, 256 << 20, 512 << 20, 2]);
}

#[test]
fn four_batches_of_the_largest_size_fill_the_room_of_the_index_stage() {
    assert_eq!((SEGMENT_BYTES, ROOMS.get(4)), (128 << 20, Some(&(SEGMENT_BYTES * 4))));
}
