use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::{Clock, Deadline};
use sift_model::package::{Package, Trust};
use sift_model::reference::{Case, Reference};
use sift_model::unfit::Unfit;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::tiny::tokenizer;

pub(crate) type Tested = Result<(), Box<dyn Error>>;

pub(crate) const FORMULA: &str = "package.json";
pub(crate) const TOKENIZER: &str = "tokenizer.json";
pub(crate) const REFERENCE: &str = "reference.bin";
pub(crate) const GPU_GRAPH: &str = "graphs.gpu/model.onnx";
pub(crate) const GPU_WEIGHTS: &str = "graphs.gpu/weights.safetensors";
pub(crate) const CPU_GRAPH: &str = "graphs.cpu/model.onnx";
pub(crate) const CPU_WEIGHTS: &str = "graphs.cpu/weights.safetensors";
pub(crate) const ALL: [&str; 7] = [FORMULA, TOKENIZER, REFERENCE, GPU_GRAPH, GPU_WEIGHTS, CPU_GRAPH, CPU_WEIGHTS];
pub(crate) const WIDTH: u32 = 4;
pub(crate) const STAGE: &str = "stage";
pub(crate) const HEADER: &str = "{\"w\":{\"dtype\":\"F32\",\"shape\":[2],\"data_offsets\":[0,8]}}";

const MINUTE: Duration = Duration::from_secs(60);
const EXAMPLE: &str = "{\"kind\":\"embedding\",\"width\":4,\"most_tokens\":512,\"vocabulary\":4096,\"query\":\"query: \",\
    \"passage\":\"passage: \",\"inputs\":[\"input_ids\",\"attention_mask\"],\"output\":\"embedding\",\
    \"files\":{\"tokenizer\":\"tokenizer.json\",\"reference\":\"reference.bin\",\
    \"gpu\":{\"graph\":\"graphs.gpu/model.onnx\",\"weights\":\"graphs.gpu/weights.safetensors\"},\
    \"cpu\":{\"graph\":\"graphs.cpu/model.onnx\",\"weights\":\"graphs.cpu/weights.safetensors\"}},\
    \"cosine\":0.5}";

pub(crate) struct Rig {
    pub memory: Memory,
    pub clock: Arc<Still>,
}

impl Rig {
    pub(crate) fn new() -> Self {
        let clock = Arc::new(Still::default());
        let shared: Arc<dyn Clock> = Arc::<Still>::clone(&clock);
        Self { memory: Memory::from(shared), clock }
    }

    pub(crate) fn deadline(&self) -> Deadline {
        Deadline::within(self.clock.as_ref(), MINUTE)
    }

    pub(crate) fn put(&self, path: &Path, bytes: &[u8]) -> Result<(), Box<dyn Error>> {
        match self.memory.remove(path) {
            Ok(()) | Err(Failure::Missing(_)) => Ok(self.memory.write(path, bytes)?),
            Err(other) => Err(other.into()),
        }
    }
}

pub(crate) struct Part {
    pub name: &'static str,
    pub bytes: Vec<u8>,
}

pub(crate) fn formula() -> String {
    EXAMPLE.to_owned()
}

pub(crate) fn safetensors(header: &str, values: &[u8]) -> Vec<u8> {
    let length = u64::try_from(header.len()).unwrap_or(0);
    [length.to_le_bytes().as_slice(), header.as_bytes(), values].concat()
}

pub(crate) fn weights() -> Vec<u8> {
    safetensors(HEADER, &[0; 8])
}

pub(crate) fn reference(width: u32) -> Result<Vec<u8>, Box<dyn Error>> {
    let cases = vec![Case { ids: vec![1, 2, 3], output: vec![0.5; sift_core::num::at(width)] }];
    Ok(Reference::new(width, cases)?.bytes())
}

pub(crate) fn parts(formula: &str) -> Result<Vec<Part>, Box<dyn Error>> {
    Ok(vec![
        Part { name: FORMULA, bytes: formula.as_bytes().to_vec() },
        Part { name: TOKENIZER, bytes: tokenizer().into_bytes() },
        Part { name: REFERENCE, bytes: reference(WIDTH)? },
        Part { name: GPU_GRAPH, bytes: b"gpu graph".to_vec() },
        Part { name: GPU_WEIGHTS, bytes: weights() },
        Part { name: CPU_GRAPH, bytes: b"cpu graph".to_vec() },
        Part { name: CPU_WEIGHTS, bytes: weights() },
    ])
}

pub(crate) fn staged(rig: &Rig, parts: &[Part]) -> Result<PathBuf, Box<dyn Error>> {
    let folder = PathBuf::from(STAGE);
    for part in parts {
        rig.put(&folder.join(part.name), &part.bytes)?;
    }
    Ok(folder)
}

pub(crate) fn named(rig: &Rig, parts: &[Part]) -> Result<ContentHash, Box<dyn Error>> {
    let staged = staged(rig, parts)?;
    Ok(Package::identity(&rig.memory, &staged, rig.deadline())?)
}

pub(crate) fn installed(rig: &Rig, parts: &[Part]) -> Result<PathBuf, Box<dyn Error>> {
    let folder = PathBuf::from(named(rig, parts)?.to_string());
    for part in parts {
        rig.put(&folder.join(part.name), &part.bytes)?;
    }
    Ok(folder)
}

pub(crate) fn with(parts: Vec<Part>, name: &str, bytes: &[u8]) -> Vec<Part> {
    parts
        .into_iter()
        .map(|part| if part.name == name { Part { bytes: bytes.to_vec(), ..part } } else { part })
        .collect()
}

pub(crate) fn placed(rig: &Rig, parts: &[Part]) -> Result<PathBuf, Box<dyn Error>> {
    let folder = PathBuf::from("a".repeat(64));
    for part in parts {
        rig.put(&folder.join(part.name), &part.bytes)?;
    }
    Ok(folder)
}

pub(crate) fn opened_by(parts: &[Part]) -> Result<Package, Box<dyn Error>> {
    let rig = Rig::new();
    let folder = placed(&rig, parts)?;
    Ok(Package::open(&rig.memory, &folder, Trust::Name, rig.deadline())?)
}

pub(crate) fn refused_by(parts: &[Part]) -> Result<Unfit, Box<dyn Error>> {
    let rig = Rig::new();
    let folder = placed(&rig, parts)?;
    Package::open(&rig.memory, &folder, Trust::Name, rig.deadline())
        .err()
        .ok_or_else(|| "the package was accepted".into())
}
