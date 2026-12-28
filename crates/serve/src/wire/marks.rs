use serde::{Deserialize, Serialize};
use serde_json::json;
use sift_core::secret::same;

pub(crate) const MARK_PATH: &str = "/v1/mark";
pub(crate) const PULSE_PATH: &str = "/v1/pulse";

#[derive(Deserialize, Serialize)]
struct MarkBody<'a> {
    mark: &'a str,
}

pub(crate) fn marked(mark: &str) -> Vec<u8> {
    json!(MarkBody { mark }).to_string().into_bytes()
}

pub(crate) fn shows(body: &[u8], mark: &str) -> bool {
    serde_json::from_slice(body).is_ok_and(|shown: MarkBody<'_>| same(shown.mark, mark))
}
