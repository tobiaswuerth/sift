use sift_core::fields::FieldValue;
use sift_core::num::wide;
use sift_proto::readout::MOST_READ_NAME;

pub(crate) fn field(name: &str, value: &str) -> Option<FieldValue> {
    let value = legible(value);
    let fits = !value.is_empty() && wide(value.len()) <= MOST_READ_NAME;
    fits.then(|| FieldValue { name: name.to_owned(), value })
}

pub(crate) fn legible(value: &str) -> String {
    let kept = |sign: char| match (sign.is_control(), sign.is_whitespace()) {
        (false, _) => Some(sign),
        (true, true) => Some(' '),
        (true, false) => None,
    };
    value.chars().filter_map(kept).collect::<String>().trim().to_owned()
}
