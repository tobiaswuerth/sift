use std::path::Path;

use serde_json::{Map, Value};
use sift_core::time::Deadline;
use sift_store::files::Files;

use crate::reading::exact;
use crate::unfit::{Unfit, piece};

const LENGTH_BYTES: u64 = 8;
const MOST_HEADER: u64 = 16 << 20;
const MOST_TENSORS: usize = 1 << 16;
const MOST_DIMENSIONS: usize = 8;
const METADATA: &str = "__metadata__";
const TENSOR_KEYS: &[&str] = &["dtype", "shape", "data_offsets"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scalar {
    Bool,
    U8,
    I8,
    U16,
    I16,
    F16,
    Bf16,
    U32,
    I32,
    F32,
    U64,
    I64,
    F64,
}

struct Spelled {
    text: &'static str,
    scalar: Scalar,
}

const SPELLED: [Spelled; 13] = [
    Spelled { text: "BOOL", scalar: Scalar::Bool },
    Spelled { text: "U8", scalar: Scalar::U8 },
    Spelled { text: "I8", scalar: Scalar::I8 },
    Spelled { text: "U16", scalar: Scalar::U16 },
    Spelled { text: "I16", scalar: Scalar::I16 },
    Spelled { text: "F16", scalar: Scalar::F16 },
    Spelled { text: "BF16", scalar: Scalar::Bf16 },
    Spelled { text: "U32", scalar: Scalar::U32 },
    Spelled { text: "I32", scalar: Scalar::I32 },
    Spelled { text: "F32", scalar: Scalar::F32 },
    Spelled { text: "U64", scalar: Scalar::U64 },
    Spelled { text: "I64", scalar: Scalar::I64 },
    Spelled { text: "F64", scalar: Scalar::F64 },
];

impl Scalar {
    #[must_use]
    pub fn spelling(self) -> &'static str {
        SPELLED.iter().find(|spelled| spelled.scalar == self).map_or("", |spelled| spelled.text)
    }

    #[must_use]
    pub const fn size(self) -> u64 {
        match self {
            Self::Bool | Self::U8 | Self::I8 => 1,
            Self::U16 | Self::I16 | Self::F16 | Self::Bf16 => 2,
            Self::U32 | Self::I32 | Self::F32 => 4,
            Self::U64 | Self::I64 | Self::F64 => 8,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recorded {
    pub name: String,
    pub scalar: Scalar,
    pub shape: Vec<u64>,
    pub from: u64,
    pub to: u64,
}

impl Recorded {
    #[must_use]
    pub fn text(&self) -> String {
        let sides: Vec<String> = self.shape.iter().map(ToString::to_string).collect();
        format!(
            "{}:{{\"dtype\":\"{}\",\"shape\":[{}],\"data_offsets\":[{},{}]}}",
            Value::from(self.name.as_str()),
            self.scalar.spelling(),
            sides.join(","),
            self.from,
            self.to
        )
    }
}

struct Placement {
    from: u64,
    to: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    tensors: Vec<Recorded>,
    start: u64,
    file: String,
}

struct Inspector<'a> {
    file: &'a str,
}

impl Inspector<'_> {
    fn refuse(&self, reason: impl Into<String>) -> Unfit {
        Unfit::part(self.file, reason)
    }

    fn tensors(&self, header: &[u8], data: u64) -> Result<Vec<Recorded>, Unfit> {
        let parsed: Value = serde_json::from_slice(header)
            .map_err(|error| self.refuse(format!("has a header that is not JSON ({error})")))?;
        let map = parsed.as_object().ok_or_else(|| self.refuse("has a header that is not a JSON object of tensors"))?;
        if separators(header) != members(&parsed) {
            return Err(self.refuse("has a header that names the same thing twice"));
        }
        let described: Vec<_> = map.iter().filter(|entry| entry.0 != METADATA).collect();
        if described.len() > MOST_TENSORS {
            return Err(self.refuse(format!("has a header of more than {MOST_TENSORS} tensors")));
        }
        let mut found = Vec::with_capacity(described.len());
        for entry in described {
            found.push(self.tensor(entry.0, entry.1, data)?);
        }
        found.sort_by(|first, second| first.from.cmp(&second.from).then(first.to.cmp(&second.to)));
        let overlapping = found.windows(2).find_map(|pair| match pair {
            [first, second] if second.from < first.to => {
                Some(format!("`{}` and `{}`", piece(&first.name), piece(&second.name)))
            }
            _ => None,
        });
        overlapping.map_or(Ok(found), |names| Err(self.refuse(format!("has a header whose tensors {names} overlap"))))
    }

    fn tensor(&self, name: &str, value: &Value, data: u64) -> Result<Recorded, Unfit> {
        let shown = piece(name);
        let wrong = |what: &str| self.refuse(format!("has a header whose tensor `{shown}` {what}"));
        let map = value.as_object().ok_or_else(|| wrong("is not a JSON object"))?;
        if let Some(unknown) = map.keys().find(|key| !TENSOR_KEYS.contains(&key.as_str())) {
            return Err(wrong(&format!("has the key `{}`, which sift does not know", piece(unknown))));
        }
        let scalar = scalar(map, &wrong)?;
        let shape = shape(map, &wrong)?;
        let extent = extent(map).ok_or_else(|| wrong("lacks `data_offsets` of two whole numbers"))?;
        let length = extent.to.checked_sub(extent.from).ok_or_else(|| wrong("has a byte range that runs backwards"))?;
        if extent.to > data {
            return Err(wrong("has a byte range outside the file"));
        }
        let counted = shape.iter().try_fold(scalar.size(), |bytes, side| bytes.checked_mul(*side));
        match counted {
            Some(bytes) if bytes == length => {
                Ok(Recorded { name: name.to_owned(), scalar, shape, from: extent.from, to: extent.to })
            }
            Some(bytes) => Err(wrong(&format!("has a shape of {bytes} bytes but a byte range of {length}"))),
            None => Err(wrong("has a shape too large to count")),
        }
    }
}

fn separators(header: &[u8]) -> usize {
    let (mut found, mut quoted, mut escaped) = (0_usize, false, false);
    for byte in header {
        match byte {
            _ if escaped => escaped = false,
            b'\\' => escaped = true,
            b'"' => quoted = !quoted,
            b':' if !quoted => found = found.saturating_add(1),
            _ => {}
        }
    }
    found
}

fn members(value: &Value) -> usize {
    match value {
        Value::Object(map) => map.values().map(members).fold(map.len(), usize::saturating_add),
        Value::Array(items) => items.iter().map(members).fold(0, usize::saturating_add),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => 0,
    }
}

impl Layout {
    pub fn read(files: &dyn Files, path: &Path, deadline: Deadline) -> Result<Self, Unfit> {
        let file = path.display().to_string();
        let reading = Inspector { file: &file };
        let length = files.length(path)?;
        if length < LENGTH_BYTES {
            return Err(reading.refuse(format!("is shorter than its {LENGTH_BYTES}-byte length")));
        }
        let prefix = exact(files, path, 0, LENGTH_BYTES, deadline)?;
        let size = prefix.first_chunk::<8>().map_or(0, |bytes| u64::from_le_bytes(*bytes));
        if size > MOST_HEADER {
            return Err(reading.refuse(format!("holds a header of {size} bytes, more than the {MOST_HEADER} allowed")));
        }
        let start = LENGTH_BYTES.saturating_add(size);
        if start > length {
            return Err(reading.refuse(format!("holds a header of {size} bytes but ends sooner")));
        }
        let header = exact(files, path, LENGTH_BYTES, size, deadline)?;
        let tensors = reading.tensors(&header, length.saturating_sub(start))?;
        Ok(Self { tensors, start, file: file.clone() })
    }

    fn refuse(&self, what: impl Into<String>) -> Unfit {
        Unfit::part(&self.file, what)
    }

    #[must_use]
    pub fn narrowed(&self, kept: impl Fn(&str) -> bool) -> Self {
        let tensors = self.tensors.iter().filter(|tensor| kept(&tensor.name)).cloned().collect();
        Self { tensors, start: self.start, file: self.file.clone() }
    }

    #[must_use]
    pub fn tensors(&self) -> &[Recorded] {
        &self.tensors
    }

    #[must_use]
    pub fn tensor(&self, name: &str) -> Option<&Recorded> {
        self.tensors.iter().find(|tensor| tensor.name == name)
    }

    pub fn values(
        &self,
        files: &dyn Files,
        path: &Path,
        tensor: &Recorded,
        deadline: Deadline,
    ) -> Result<Vec<u8>, Unfit> {
        let from = self
            .start
            .checked_add(tensor.from)
            .ok_or_else(|| self.refuse("has a byte range past the end of the file"))?;
        let length =
            tensor.to.checked_sub(tensor.from).ok_or_else(|| self.refuse("has a byte range that runs backwards"))?;
        Ok(exact(files, path, from, length, deadline)?)
    }
}

fn extent(map: &Map<String, Value>) -> Option<Placement> {
    let [from, to] = map.get("data_offsets")?.as_array()?.as_slice() else { return None };
    Some(Placement { from: from.as_u64()?, to: to.as_u64()? })
}

fn scalar(map: &Map<String, Value>, wrong: &dyn Fn(&str) -> Unfit) -> Result<Scalar, Unfit> {
    let named = map.get("dtype").and_then(Value::as_str).ok_or_else(|| wrong("lacks a `dtype` of text"))?;
    let found = SPELLED.iter().find(|spelled| spelled.text == named);
    found
        .map(|spelled| spelled.scalar)
        .ok_or_else(|| wrong(&format!("has the element `{}`, which sift cannot read", piece(named))))
}

fn shape(map: &Map<String, Value>, wrong: &dyn Fn(&str) -> Unfit) -> Result<Vec<u64>, Unfit> {
    let list = map.get("shape").and_then(Value::as_array).ok_or_else(|| wrong("lacks a `shape` list"))?;
    if list.len() > MOST_DIMENSIONS {
        return Err(wrong(&format!("has a `shape` of more than {MOST_DIMENSIONS} dimensions")));
    }
    let sides = list.iter().map(Value::as_u64).collect::<Option<Vec<u64>>>();
    sides.ok_or_else(|| wrong("has a `shape` that is not whole numbers"))
}
