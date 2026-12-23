use std::collections::BTreeMap;
use std::fmt;
use std::marker::PhantomData;

use serde::Deserialize;
use serde::de::value::MapAccessDeserializer;
use serde::de::{Deserializer, Error, IgnoredAny, MapAccess, SeqAccess, Visitor};
use sift_core::text::Kind;
use sift_proto::block::Piece;

pub(super) const MOST_SHOWN: usize = 256 << 10;
pub(super) const PIECE_ROOM: usize = 512 << 10;
const LINE_ENDS: [char; 2] = ['\r', '\n'];

pub(super) struct NotebookObject<T> {
    pub(super) held: T,
}

struct NotebookKeys<T> {
    kind: PhantomData<T>,
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for NotebookObject<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(NotebookKeys { kind: PhantomData })
    }
}

impl<'de, T: Deserialize<'de>> Visitor<'de> for NotebookKeys<T> {
    type Value = NotebookObject<T>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an object")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        T::deserialize(MapAccessDeserializer::new(map)).map(|held| NotebookObject { held })
    }
}

#[derive(Default)]
pub(super) struct NotebookText {
    pub(super) text: String,
    room: Option<usize>,
    pub(super) cut: bool,
}

impl NotebookText {
    fn take(&mut self, more: &str) {
        let room = self.room.map_or(usize::MAX, |room| room.saturating_sub(self.text.len()));
        let kept = more.get(..more.floor_char_boundary(room)).unwrap_or_default();
        self.cut = self.cut || kept.len() < more.len();
        self.text.push_str(kept);
    }
}

impl<'de> Visitor<'de> for NotebookText {
    type Value = Self;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a text or its lines")
    }

    fn visit_str<E: Error>(mut self, v: &str) -> Result<Self, E> {
        self.take(v);
        Ok(self)
    }

    fn visit_seq<A: SeqAccess<'de>>(mut self, mut seq: A) -> Result<Self, A::Error> {
        while let Some(line) = seq.next_element::<String>()? {
            self.take(&line);
        }
        Ok(self)
    }
}

pub(super) struct NotebookSource(pub(super) NotebookText);

impl<'de> Deserialize<'de> for NotebookSource {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(NotebookText::default()).map(Self)
    }
}

pub(super) struct NotebookShown(pub(super) NotebookText);

impl<'de> Deserialize<'de> for NotebookShown {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(NotebookText { room: Some(MOST_SHOWN), ..NotebookText::default() }).map(Self)
    }
}

#[derive(Default)]
pub(super) struct AttachedNames(pub(super) Vec<String>);

impl<'de> Visitor<'de> for AttachedNames {
    type Value = Self;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an object")
    }

    fn visit_map<A: MapAccess<'de>>(mut self, mut map: A) -> Result<Self, A::Error> {
        while let Some(name) = map.next_key::<String>()? {
            map.next_value::<BTreeMap<String, IgnoredAny>>()?;
            self.0.push(name);
        }
        Ok(self)
    }
}

impl<'de> Deserialize<'de> for AttachedNames {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(Self::default())
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum NotebookGiven<T> {
    Meant(T),
    Other(IgnoredAny),
}

pub(super) fn meant<'de, D: Deserializer<'de>, T: Deserialize<'de>>(deserializer: D) -> Result<Option<T>, D::Error> {
    NotebookGiven::deserialize(deserializer).map(|given| match given {
        NotebookGiven::Meant(value) => Some(value),
        NotebookGiven::Other(IgnoredAny) => None,
    })
}

pub(super) fn said(kind: Kind, text: &str) -> Vec<Piece> {
    let mut rest = text.trim_matches(LINE_ENDS).trim_end();
    let mut parts = Vec::new();
    while rest.len() > PIECE_ROOM {
        let (part, after) = rest.split_at_checked(lined(rest, PIECE_ROOM).len()).unwrap_or((rest, ""));
        parts.push(part.trim_end_matches(LINE_ENDS));
        rest = after;
    }
    parts.push(rest);
    let kept = parts.into_iter().filter(|part| !part.trim().is_empty());
    kept.map(|part| Piece { kind, text: part.to_owned(), place: None, marked: false }).collect()
}

pub(super) fn lined(text: &str, room: usize) -> &str {
    let head = text.get(..text.floor_char_boundary(room)).unwrap_or_default();
    head.rfind('\n').and_then(|end| head.get(..=end)).unwrap_or(head)
}
