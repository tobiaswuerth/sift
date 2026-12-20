#[test]
fn only_a_refused_breakaway_is_tried_again_without_it() {
    let refused = Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
    let broken = Err(std::io::Error::from(std::io::ErrorKind::NotFound));
    assert!(sift_start::retried(&refused));
    assert!(!sift_start::retried(&broken));
    assert!(!sift_start::retried(&Ok(())));
}
