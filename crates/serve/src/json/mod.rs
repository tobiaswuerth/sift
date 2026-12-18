pub(crate) mod calls;
pub(crate) mod parsed;
pub(crate) mod replies;
pub(crate) mod rpc;

use serde_json::{Map, Value};
use sift_engine::reply::Reply;

#[must_use]
pub fn object(pairs: &[(&str, Option<&str>)]) -> String {
    let mut object = Map::new();
    for (key, value) in pairs {
        object.insert((*key).to_owned(), value.map_or(Value::Null, |value| Value::String(value.to_owned())));
    }
    format!("{:#}", Value::Object(object))
}

#[must_use]
pub fn shown(reply: &Reply) -> String {
    format!("{:#}", replies::encoded(reply))
}
