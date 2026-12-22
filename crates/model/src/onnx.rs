use std::collections::BTreeSet;
use std::fmt;

use crate::protobuf::Emitter;

pub(crate) const MODEL_IR_VERSION: u32 = 1;
pub(crate) const MODEL_GRAPH: u32 = 7;
pub(crate) const MODEL_OPSET_IMPORT: u32 = 8;

pub(crate) const OPSET_DOMAIN: u32 = 1;
pub(crate) const OPSET_VERSION: u32 = 2;

pub(crate) const GRAPH_NODE: u32 = 1;
pub(crate) const GRAPH_NAME: u32 = 2;
const GRAPH_INITIALIZER: u32 = 5;
pub(crate) const GRAPH_INPUT: u32 = 11;
pub(crate) const GRAPH_OUTPUT: u32 = 12;

pub(crate) const NODE_INPUT: u32 = 1;
pub(crate) const NODE_OUTPUT: u32 = 2;
pub(crate) const NODE_NAME: u32 = 3;
pub(crate) const NODE_OPERATOR: u32 = 4;
pub(crate) const NODE_ATTRIBUTE: u32 = 5;

const ATTRIBUTE_NAME: u32 = 1;
const ATTRIBUTE_FLOAT: u32 = 2;
const ATTRIBUTE_INT: u32 = 3;
const ATTRIBUTE_STRING: u32 = 4;
const ATTRIBUTE_INTS: u32 = 8;
const ATTRIBUTE_KIND: u32 = 20;

const ATTRIBUTE_KIND_FLOAT: u64 = 1;
const ATTRIBUTE_KIND_INT: u64 = 2;
const ATTRIBUTE_KIND_STRING: u64 = 3;
const ATTRIBUTE_KIND_INTS: u64 = 7;

const TENSOR_DIMS: u32 = 1;
const TENSOR_DATA_TYPE: u32 = 2;
const TENSOR_NAME: u32 = 8;
const TENSOR_RAW_DATA: u32 = 9;
const TENSOR_EXTERNAL_DATA: u32 = 13;
const TENSOR_DATA_LOCATION: u32 = 14;

const DATA_LOCATION_EXTERNAL: u64 = 1;

const ENTRY_KEY: u32 = 1;
const ENTRY_VALUE: u32 = 2;

const EXTERNAL_LOCATION_KEY: &str = "location";
const EXTERNAL_OFFSET_KEY: &str = "offset";
const EXTERNAL_LENGTH_KEY: &str = "length";

const VALUE_INFO_NAME: u32 = 1;
const VALUE_INFO_TYPE: u32 = 2;

const TYPE_TENSOR: u32 = 1;
const TYPE_TENSOR_ELEMENT: u32 = 1;
const TYPE_TENSOR_SHAPE: u32 = 2;

const SHAPE_DIMENSION: u32 = 1;
const DIMENSION_VALUE: u32 = 1;
const DIMENSION_PARAM: u32 = 2;

const DATA_TYPE_FLOAT: u64 = 1;
const DATA_TYPE_INT8: u64 = 3;
const DATA_TYPE_INT32: u64 = 6;
const DATA_TYPE_INT64: u64 = 7;
const DATA_TYPE_FLOAT16: u64 = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Flaw {
    Repeated(String),
    Missing { node: String, input: String },
    Unmade(String),
}

impl fmt::Display for Flaw {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Repeated(name) => {
                write!(
                    formatter,
                    "the graph names `{name}` twice: give every input, tensor, node and output its own name"
                )
            }
            Self::Missing { node, input } => write!(
                formatter,
                "the node `{node}` reads `{input}`, which no graph input, tensor or earlier node provides: name an \
                 input, a tensor or a node before it"
            ),
            Self::Unmade(name) => write!(
                formatter,
                "the graph's output `{name}` is provided by no input, tensor or node: name one that is"
            ),
        }
    }
}

impl std::error::Error for Flaw {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Element {
    Float,
    Float16,
    Int8,
    Int32,
    Int64,
}

impl Element {
    const fn code(self) -> u64 {
        match self {
            Self::Float => DATA_TYPE_FLOAT,
            Self::Float16 => DATA_TYPE_FLOAT16,
            Self::Int8 => DATA_TYPE_INT8,
            Self::Int32 => DATA_TYPE_INT32,
            Self::Int64 => DATA_TYPE_INT64,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dimension {
    Fixed(u64),
    Named(String),
}

impl Dimension {
    fn encoded(&self) -> Emitter {
        let mut writer = Emitter::default();
        match self {
            Self::Fixed(size) => writer.natural(DIMENSION_VALUE, *size),
            Self::Named(name) => writer.text(DIMENSION_PARAM, name),
        }
        writer
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValueInfo {
    pub name: String,
    pub element: Element,
    pub shape: Vec<Dimension>,
}

impl ValueInfo {
    pub(crate) fn encoded(&self) -> Emitter {
        let mut shape = Emitter::default();
        for dimension in &self.shape {
            shape.message(SHAPE_DIMENSION, &dimension.encoded());
        }
        let mut tensor = Emitter::default();
        tensor.natural(TYPE_TENSOR_ELEMENT, self.element.code());
        tensor.message(TYPE_TENSOR_SHAPE, &shape);
        let mut kind = Emitter::default();
        kind.message(TYPE_TENSOR, &tensor);
        let mut writer = Emitter::default();
        writer.text(VALUE_INFO_NAME, &self.name);
        writer.message(VALUE_INFO_TYPE, &kind);
        writer
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Setting {
    Int(i64),
    Ints(Vec<i64>),
    Float(f32),
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Attribute {
    pub name: String,
    pub setting: Setting,
}

impl Attribute {
    pub(crate) fn encoded(&self) -> Emitter {
        let mut writer = Emitter::default();
        writer.text(ATTRIBUTE_NAME, &self.name);
        let kind = match &self.setting {
            Setting::Float(value) => {
                writer.float(ATTRIBUTE_FLOAT, *value);
                ATTRIBUTE_KIND_FLOAT
            }
            Setting::Int(value) => {
                writer.integer(ATTRIBUTE_INT, *value);
                ATTRIBUTE_KIND_INT
            }
            Setting::Text(value) => {
                writer.text(ATTRIBUTE_STRING, value);
                ATTRIBUTE_KIND_STRING
            }
            Setting::Ints(values) => {
                for value in values {
                    writer.integer(ATTRIBUTE_INTS, *value);
                }
                ATTRIBUTE_KIND_INTS
            }
        };
        writer.natural(ATTRIBUTE_KIND, kind);
        writer
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub name: String,
    pub operator: String,
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub attributes: Vec<Attribute>,
}

impl Node {
    fn encoded(&self) -> Emitter {
        let mut writer = Emitter::default();
        self.inputs.iter().for_each(|input| writer.text(NODE_INPUT, input));
        self.outputs.iter().for_each(|output| writer.text(NODE_OUTPUT, output));
        writer.text(NODE_NAME, &self.name);
        writer.text(NODE_OPERATOR, &self.operator);
        self.attributes.iter().for_each(|attribute| writer.message(NODE_ATTRIBUTE, &attribute.encoded()));
        writer
    }

    fn check<'a>(&'a self, values: &mut BTreeSet<&'a str>, nodes: &mut BTreeSet<&'a str>) -> Result<(), Flaw> {
        if !self.name.is_empty() {
            claim(nodes, &self.name)?;
        }
        let unknown = self.inputs.iter().find(|input| !input.is_empty() && !values.contains(input.as_str()));
        if let Some(input) = unknown {
            return Err(Flaw::Missing { node: self.name.clone(), input: input.clone() });
        }
        self.outputs.iter().try_for_each(|output| claim(values, output))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct External {
    pub location: String,
    pub offset: u64,
    pub length: u64,
}

impl External {
    fn write_into(&self, writer: &mut Emitter) {
        let entries = [
            (EXTERNAL_LOCATION_KEY, self.location.clone()),
            (EXTERNAL_OFFSET_KEY, self.offset.to_string()),
            (EXTERNAL_LENGTH_KEY, self.length.to_string()),
        ];
        for (key, value) in &entries {
            let mut entry = Emitter::default();
            entry.text(ENTRY_KEY, key);
            entry.text(ENTRY_VALUE, value);
            writer.message(TENSOR_EXTERNAL_DATA, &entry);
        }
        writer.natural(TENSOR_DATA_LOCATION, DATA_LOCATION_EXTERNAL);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Contents {
    Raw(Vec<u8>),
    External(External),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tensor {
    pub name: String,
    pub element: Element,
    pub dims: Vec<u64>,
    pub contents: Contents,
}

impl Tensor {
    fn encoded(&self) -> Emitter {
        let mut writer = Emitter::default();
        self.dims.iter().for_each(|size| writer.natural(TENSOR_DIMS, *size));
        writer.natural(TENSOR_DATA_TYPE, self.element.code());
        writer.text(TENSOR_NAME, &self.name);
        match &self.contents {
            Contents::Raw(bytes) => writer.bytes(TENSOR_RAW_DATA, bytes),
            Contents::External(place) => place.write_into(&mut writer),
        }
        writer
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Graph {
    pub name: String,
    pub nodes: Vec<Node>,
    pub tensors: Vec<Tensor>,
    pub inputs: Vec<ValueInfo>,
    pub outputs: Vec<ValueInfo>,
}

impl Graph {
    fn encoded(&self) -> Emitter {
        let mut writer = Emitter::default();
        self.nodes.iter().for_each(|node| writer.message(GRAPH_NODE, &node.encoded()));
        writer.text(GRAPH_NAME, &self.name);
        self.tensors.iter().for_each(|tensor| writer.message(GRAPH_INITIALIZER, &tensor.encoded()));
        self.inputs.iter().for_each(|input| writer.message(GRAPH_INPUT, &input.encoded()));
        self.outputs.iter().for_each(|output| writer.message(GRAPH_OUTPUT, &output.encoded()));
        writer
    }

    fn check(&self) -> Result<(), Flaw> {
        let mut values = BTreeSet::new();
        let provided =
            self.inputs.iter().map(|input| &input.name).chain(self.tensors.iter().map(|tensor| &tensor.name));
        for name in provided {
            claim(&mut values, name)?;
        }
        let mut nodes = BTreeSet::new();
        for node in &self.nodes {
            node.check(&mut values, &mut nodes)?;
        }
        let unmade = self.outputs.iter().find(|output| !values.contains(output.name.as_str()));
        if let Some(output) = unmade {
            return Err(Flaw::Unmade(output.name.clone()));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opset {
    pub domain: String,
    pub version: u64,
}

impl Opset {
    fn encoded(&self) -> Emitter {
        let mut writer = Emitter::default();
        writer.text(OPSET_DOMAIN, &self.domain);
        writer.natural(OPSET_VERSION, self.version);
        writer
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct NetworkModel {
    pub ir_version: u64,
    pub opsets: Vec<Opset>,
    pub graph: Graph,
}

impl NetworkModel {
    pub fn encoded(&self) -> Result<Vec<u8>, Flaw> {
        self.graph.check()?;
        let mut writer = Emitter::default();
        writer.natural(MODEL_IR_VERSION, self.ir_version);
        writer.message(MODEL_GRAPH, &self.graph.encoded());
        self.opsets.iter().for_each(|opset| writer.message(MODEL_OPSET_IMPORT, &opset.encoded()));
        Ok(writer.finish())
    }
}

fn claim<'a>(names: &mut BTreeSet<&'a str>, name: &'a str) -> Result<(), Flaw> {
    if names.insert(name) { Ok(()) } else { Err(Flaw::Repeated(name.to_owned())) }
}
