use sift_sync::ROOMS;

#[test]
fn the_shipped_rooms_match_the_bounds_for_each_stage() {
    assert_eq!(ROOMS, [1 << 12, 1 << 8, 1 << 16, 256 << 20, 512 << 20, 2]);
}
