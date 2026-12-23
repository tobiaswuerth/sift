use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::package::Package;
use sift_model::protobuf::Emitter;
use sift_store::disk::Disk;

use crate::clock::Still;
use crate::tiny::id;

const CPU_GRAPH: &str = "graphs.cpu/model.onnx";
const NAMING: Duration = Duration::from_secs(30);
const GRAPH_OF_MODEL: u32 = 7;
const GRAPH_STEP: u32 = 1;
const GRAPH_LABEL: u32 = 2;
const GRAPH_CONSTANT: u32 = 5;
const GRAPH_TAKES: u32 = 11;
const GRAPH_GIVES: u32 = 12;
const STEP_TAKES: u32 = 1;
const STEP_GIVES: u32 = 2;
const STEP_LABEL: u32 = 3;
const STEP_OPERATOR: u32 = 4;
const STEP_SETTING: u32 = 5;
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
const WHOLE: u64 = 7;
const TRUTH: u64 = 9;

struct Computation<'a> {
    operator: &'a str,
    takes: &'a [&'a str],
    gives: &'a [&'a str],
    settings: Vec<Emitter>,
}

impl Computation<'_> {
    fn written(self) -> Emitter {
        let mut step = Emitter::default();
        self.takes.iter().for_each(|name| step.text(STEP_TAKES, name));
        self.gives.iter().for_each(|name| step.text(STEP_GIVES, name));
        step.text(STEP_LABEL, &format!("{}_step", self.gives.concat()));
        step.text(STEP_OPERATOR, self.operator);
        self.settings.iter().for_each(|setting| step.message(STEP_SETTING, setting));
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
    body.message(GRAPH_STEP, &again.written());
    body.message(GRAPH_STEP, &same.written());
    body.text(GRAPH_LABEL, "round");
    for (name, element) in [("turn", WHOLE), ("again", TRUTH), ("held", WHOLE)] {
        body.message(GRAPH_TAKES, &scalar(name, element));
    }
    body.message(GRAPH_GIVES, &scalar("still", TRUTH));
    body.message(GRAPH_GIVES, &scalar("kept", WHOLE));
    let mut setting = Emitter::default();
    setting.text(SETTING_LABEL, "body");
    setting.message(SETTING_GRAPH, &body);
    setting.natural(SETTING_KIND, KIND_GRAPH);
    setting
}

fn endless(word: u32) -> Vec<u8> {
    let mut wanted = Emitter::default();
    wanted.natural(CONSTANT_TYPE, WHOLE);
    wanted.text(CONSTANT_LABEL, "stuck_word");
    wanted.bytes(CONSTANT_BYTES, &i64::from(word).to_le_bytes());
    let steps = [
        Computation {
            operator: "Equal",
            takes: &["input_ids", "stuck_word"],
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
        graph.message(GRAPH_STEP, &step.written());
    }
    graph.message(GRAPH_CONSTANT, &wanted);
    graph.message(GRAPH_GIVES, &scalar("stuck_end", WHOLE));
    model.message(GRAPH_OF_MODEL, &graph);
    model.finish()
}

pub fn stuck_on(package: &Path, word: &str) -> Result<PathBuf, Box<dyn Error>> {
    let graph = package.join(CPU_GRAPH);
    let mut bytes = fs::read(&graph)?;
    bytes.extend(endless(id(word).ok_or("a word of the vocabulary")?));
    fs::write(&graph, bytes)?;
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), NAMING);
    let name = Package::identity(&Disk::from(clock), package, deadline)?;
    let renamed = package.with_file_name(name.to_string());
    fs::rename(package, &renamed)?;
    Ok(renamed)
}
