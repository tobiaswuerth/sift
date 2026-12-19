use std::fmt;
use std::path::{Path, PathBuf};

use ort::environment::Environment;
use ort::value::TensorRef;

const ENVIRONMENT: &str = "sift";
const TOKEN_INPUT: &str = "input_ids";
const MASK_INPUT: &str = "attention_mask";
const VECTOR_OUTPUT: &str = "vectors";
const PRESENT: i64 = 1;
const ABSENT: i64 = 0;
const PADDING: i64 = 0;

#[derive(Debug)]
pub enum Breakdown {
    Library { path: PathBuf, cause: String },
    Runtime(String),
    Empty,
    Shape(String),
}

impl fmt::Display for Breakdown {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Library { path, cause } => {
                write!(shown, "the runtime library {} cannot be loaded: {cause}", path.display())
            }
            Self::Runtime(cause) => write!(shown, "the runtime failed: {cause}"),
            Self::Empty => write!(shown, "a row holds no token: every row needs at least one"),
            Self::Shape(found) => write!(shown, "the graph answered a shape sift cannot read: {found}"),
        }
    }
}

impl std::error::Error for Breakdown {}

fn failed(error: &impl fmt::Display) -> Breakdown {
    Breakdown::Runtime(error.to_string())
}

pub struct Runtime {
    environment: Environment,
}

impl Runtime {
    pub fn open(library: &Path) -> Result<Self, Breakdown> {
        let refused = |cause: String| Breakdown::Library { path: library.to_owned(), cause };
        let builder = ort::init_from(library).map_err(|error| refused(error.to_string()))?;
        let environment = builder.with_name(ENVIRONMENT).build().map_err(|error| failed(&error))?;
        Ok(Self { environment })
    }

    pub fn cpu(&self, graph: &Path, threads: usize) -> Result<Session, Breakdown> {
        let builder = ort::session::Session::builder(&self.environment).map_err(|error| failed(&error))?;
        let mut builder = builder.with_intra_threads(threads).map_err(|error| failed(&error))?;
        let inner = builder.commit_from_file(graph).map_err(|error| failed(&error))?;
        Ok(Session { inner })
    }
}

pub struct Session {
    inner: ort::session::Session,
}

struct Padded {
    ids: Vec<i64>,
    mask: Vec<i64>,
    shape: [usize; 2],
}

fn padded(rows: &[Vec<u32>]) -> Result<Padded, Breakdown> {
    if rows.iter().any(Vec::is_empty) {
        return Err(Breakdown::Empty);
    }
    let longest = rows.iter().map(Vec::len).max().unwrap_or_default();
    let mut padded = Padded { ids: Vec::new(), mask: Vec::new(), shape: [rows.len(), longest] };
    for row in rows {
        for column in 0..longest {
            let id = row.get(column).map(|id| i64::from(*id));
            padded.ids.push(id.unwrap_or(PADDING));
            padded.mask.push(id.map_or(ABSENT, |_| PRESENT));
        }
    }
    Ok(padded)
}

impl Session {
    pub fn embed(&mut self, rows: &[Vec<u32>]) -> Result<Vec<Vec<f32>>, Breakdown> {
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let padded = padded(rows)?;
        let ids = TensorRef::from_array_view((padded.shape, padded.ids.as_slice())).map_err(|error| failed(&error))?;
        let mask =
            TensorRef::from_array_view((padded.shape, padded.mask.as_slice())).map_err(|error| failed(&error))?;
        let outputs =
            self.inner.run(ort::inputs![TOKEN_INPUT => ids, MASK_INPUT => mask]).map_err(|error| failed(&error))?;
        let Some(vectors) = outputs.get(VECTOR_OUTPUT) else {
            return Err(Breakdown::Shape(format!("no output {VECTOR_OUTPUT}")));
        };
        let (shape, values) = vectors.try_extract_tensor::<f32>().map_err(|error| failed(&error))?;
        let width = match shape.get(1).copied().map(usize::try_from) {
            Some(Ok(width)) if width > 0 => width,
            _ => return Err(Breakdown::Shape(format!("{shape:?}"))),
        };
        Ok(values.chunks_exact(width).map(<[f32]>::to_vec).collect())
    }
}
