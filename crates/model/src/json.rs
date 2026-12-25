use serde_json::{Map, Value};
use sift_core::num::{far, thin};

use crate::unfit::{Unfit, piece};

pub(crate) fn parsed(bytes: &[u8], fault: impl Fn(String) -> Unfit) -> Result<Value, Unfit> {
    serde_json::from_slice(bytes).map_err(|error| fault(format!("is not JSON ({error})")))
}

pub(crate) fn object<'a>(
    value: &'a Value,
    place: &str,
    keys: &[&str],
    fault: impl Fn(String) -> Unfit,
) -> Result<&'a Map<String, Value>, Unfit> {
    let map = value.as_object().ok_or_else(|| fault(format!("holds {place} as something other than a JSON object")))?;
    let unknown = map.keys().find(|key| !keys.contains(&key.as_str()));
    unknown
        .map_or(Ok(map), |key| Err(fault(format!("has the key `{}` in {place}, which sift does not know", piece(key)))))
}

pub(crate) fn field<'a>(
    map: &'a Map<String, Value>,
    key: &str,
    fault: impl Fn(String) -> Unfit,
) -> Result<&'a Value, Unfit> {
    map.get(key).ok_or_else(|| fault(format!("lacks `{key}`")))
}

pub(crate) fn bounded(
    map: &Map<String, Value>,
    key: &str,
    most: u64,
    fault: impl Fn(String) -> Unfit + Copy,
) -> Result<u32, Unfit> {
    let found =
        field(map, key, fault)?.as_u64().ok_or_else(|| fault(format!("has a `{key}` that is not a whole number")))?;
    if !(1..=most).contains(&found) {
        return Err(fault(format!("has a `{key}` of {found}, which must lie between 1 and {most}")));
    }
    Ok(thin(far(found)))
}
