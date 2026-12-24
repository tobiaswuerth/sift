use std::fmt;

use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

struct TextList;

impl<'de> Visitor<'de> for TextList {
    type Value = Vec<String>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a text or a list of texts")
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
        Ok(vec![v.to_owned()])
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(Vec::new())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut found = Vec::new();
        while let Some(item) = seq.next_element::<String>()? {
            found.push(item);
        }
        Ok(found)
    }
}

pub(crate) fn texts<'de, D: Deserializer<'de>>(given: D) -> Result<Vec<String>, D::Error> {
    given.deserialize_any(TextList)
}

pub(crate) fn switch<'de, D: Deserializer<'de>>(given: D) -> Result<bool, D::Error> {
    Option::<bool>::deserialize(given).map(Option::unwrap_or_default)
}

pub(crate) fn listed<S: Serializer>(texts: &[String], taker: S) -> Result<S::Ok, S::Error> {
    texts.serialize(taker)
}
