use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::{Clock, Deadline};
use sift_model::layout_package::LayoutPackage;
use sift_model::onnx::{
    GRAPH_INITIALIZER, GRAPH_INPUT, GRAPH_NAME, GRAPH_NODE, GRAPH_OUTPUT, NODE_ATTRIBUTE, NODE_INPUT, NODE_NAME,
    NODE_OPERATOR, NODE_OUTPUT,
};
use sift_model::package::{Device, Package, Trust};
use sift_model::protobuf::Emitter;
use sift_model::unfit::Unfit;
use sift_store::disk::Disk;
use sift_store::files::Files;

use crate::clock::Still;
use crate::tiny::id;

const CPU_GRAPH: &str = "graphs.cpu/model.onnx";
const NAMING: Duration = Duration::from_secs(30);
const GRAPH_OF_MODEL: u32 = 7;
const SETTING_LABEL: u32 = 1;
const SETTING_NUMBER: u32 = 3;
const SETTING_GRAPH: u32 = 6;
const SETTING_KIND: u32 = 20;
const KIND_NUMBER: u64 = 2;
const KIND_GRAPH: u64 = 5;
const CONSTANT_TYPE: u32 = 2;
const CONSTANT_LABEL: u32 = 8;
const CONSTANT_BYTES: u32 = 9;
const VALUE_LABEL: u32 = 1;
const VALUE_TYPE: u32 = 2;
const TYPE_OF_TENSOR: u32 = 1;
const TENSOR_ELEMENT: u32 = 1;
const TENSOR_SHAPE: u32 = 2;
const REAL: u64 = 1;
const WHOLE: u64 = 7;
const TRUTH: u64 = 9;
const BLACK_PIXEL: f32 = 0.0;

type NameOfContents = fn(&dyn Files, &Path, Deadline) -> Result<ContentHash, Unfit>;

struct StuckOn<'a> {
    input: &'a str,
    element: u64,
    value: &'a [u8],
}

struct Computation<'a> {
    operator: &'a str,
    takes: &'a [&'a str],
    gives: &'a [&'a str],
    settings: Vec<Emitter>,
}

impl Computation<'_> {
    fn written(self) -> Emitter {
        let mut step = Emitter::default();
        self.takes.iter().for_each(|name| step.text(NODE_INPUT, name));
        self.gives.iter().for_each(|name| step.text(NODE_OUTPUT, name));
        step.text(NODE_NAME, &format!("{}_step", self.gives.concat()));
        step.text(NODE_OPERATOR, self.operator);
        self.settings.iter().for_each(|setting| step.message(NODE_ATTRIBUTE, setting));
        step
    }
}

fn numbered(name: &str, value: u64) -> Emitter {
    let mut setting = Emitter::default();
    setting.text(SETTING_LABEL, name);
    setting.natural(SETTING_NUMBER, value);
    setting.natural(SETTING_KIND, KIND_NUMBER);
    setting
}

fn scalar(name: &str, element: u64) -> Emitter {
    let (mut tensor, mut kind, mut value) = (Emitter::default(), Emitter::default(), Emitter::default());
    tensor.natural(TENSOR_ELEMENT, element);
    tensor.message(TENSOR_SHAPE, &Emitter::default());
    kind.message(TYPE_OF_TENSOR, &tensor);
    value.text(VALUE_LABEL, name);
    value.message(VALUE_TYPE, &kind);
    value
}

fn round() -> Emitter {
    let mut body = Emitter::default();
    let again = Computation { operator: "Identity", takes: &["again"], gives: &["still"], settings: Vec::new() };
    let same = Computation { operator: "Identity", takes: &["held"], gives: &["kept"], settings: Vec::new() };
    body.message(GRAPH_NODE, &again.written());
    body.message(GRAPH_NODE, &same.written());
    body.text(GRAPH_NAME, "round");
    for (name, element) in [("turn", WHOLE), ("again", TRUTH), ("held", WHOLE)] {
        body.message(GRAPH_INPUT, &scalar(name, element));
    }
    body.message(GRAPH_OUTPUT, &scalar("still", TRUTH));
    body.message(GRAPH_OUTPUT, &scalar("kept", WHOLE));
    let mut setting = Emitter::default();
    setting.text(SETTING_LABEL, "body");
    setting.message(SETTING_GRAPH, &body);
    setting.natural(SETTING_KIND, KIND_GRAPH);
    setting
}

fn endless(on: &StuckOn<'_>) -> Vec<u8> {
    let mut wanted = Emitter::default();
    wanted.natural(CONSTANT_TYPE, on.element);
    wanted.text(CONSTANT_LABEL, "stuck_value");
    wanted.bytes(CONSTANT_BYTES, on.value);
    let steps = [
        Computation {
            operator: "Equal",
            takes: &[on.input, "stuck_value"],
            gives: &["stuck_same"],
            settings: Vec::new(),
        },
        Computation {
            operator: "Cast",
            takes: &["stuck_same"],
            gives: &["stuck_ones"],
            settings: vec![numbered("to", WHOLE)],
        },
        Computation {
            operator: "ReduceMax",
            takes: &["stuck_ones"],
            gives: &["stuck_any"],
            settings: vec![numbered("keepdims", 0)],
        },
        Computation {
            operator: "Cast",
            takes: &["stuck_any"],
            gives: &["stuck_go"],
            settings: vec![numbered("to", TRUTH)],
        },
        Computation {
            operator: "Loop",
            takes: &["", "stuck_go", "stuck_any"],
            gives: &["stuck_end"],
            settings: vec![round()],
        },
    ];
    let (mut graph, mut model) = (Emitter::default(), Emitter::default());
    for step in steps {
        graph.message(GRAPH_NODE, &step.written());
    }
    graph.message(GRAPH_INITIALIZER, &wanted);
    graph.message(GRAPH_OUTPUT, &scalar("stuck_end", WHOLE));
    model.message(GRAPH_OF_MODEL, &graph);
    model.finish()
}

fn hung(package: &Path, graph: &Path, on: &StuckOn<'_>, naming: NameOfContents) -> Result<PathBuf, Box<dyn Error>> {
    let mut bytes = fs::read(graph)?;
    bytes.extend(endless(on));
    fs::write(graph, bytes)?;
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), NAMING);
    let name = naming(&Disk::from(clock), package, deadline)?;
    let renamed = package.with_file_name(name.to_string());
    fs::rename(package, &renamed)?;
    Ok(renamed)
}

pub fn stuck_on(package: &Path, word: &str) -> Result<PathBuf, Box<dyn Error>> {
    let value = i64::from(id(word).ok_or("a word of the vocabulary")?).to_le_bytes();
    let on = StuckOn { input: "input_ids", element: WHOLE, value: &value };
    hung(package, &package.join(CPU_GRAPH), &on, Package::identity)
}

pub fn stuck_on_black(layout: &Path) -> Result<PathBuf, Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), NAMING);
    let held = LayoutPackage::open(&Disk::from(clock), layout, Trust::Contents, deadline)?;
    let on = StuckOn { input: "pixels", element: REAL, value: &BLACK_PIXEL.to_le_bytes() };
    hung(layout, &held.files(Device::Cpu).graph, &on, LayoutPackage::identity)
}
