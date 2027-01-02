use serde_json::{Map, Value};
use sift_core::num::{far, thin};

use crate::unfit::piece;

pub(crate) fn parsed<E>(bytes: &[u8], fault: impl Fn(String) -> E) -> Result<Value, E> {
    serde_json::from_slice(bytes).map_err(|error| fault(format!("is not JSON ({error})")))
}

pub(crate) fn object<'a, E>(
    value: &'a Value,
    place: &str,
    keys: &[&str],
    fault: impl Fn(String) -> E,
) -> Result<&'a Map<String, Value>, E> {
    let map = value.as_object().ok_or_else(|| fault(format!("holds {place} as something other than a JSON object")))?;
    let unknown = map.keys().find(|key| !keys.contains(&key.as_str()));
    unknown
        .map_or(Ok(map), |key| Err(fault(format!("has the key `{}` in {place}, which sift does not know", piece(key)))))
}

pub(crate) fn field<'a, E>(
    map: &'a Map<String, Value>,
    key: &str,
    fault: impl Fn(String) -> E,
) -> Result<&'a Value, E> {
    map.get(key).ok_or_else(|| fault(format!("lacks `{key}`")))
}

pub(crate) fn bounded<E>(
    map: &Map<String, Value>,
    key: &str,
    most: u64,
    fault: impl Fn(String) -> E + Copy,
) -> Result<u32, E> {
    let found =
        field(map, key, fault)?.as_u64().ok_or_else(|| fault(format!("has a `{key}` that is not a whole number")))?;
    if !(1..=most).contains(&found) {
        return Err(fault(format!("has a `{key}` of {found}, which must lie between 1 and {most}")));
    }
    Ok(thin(far(found)))
}
