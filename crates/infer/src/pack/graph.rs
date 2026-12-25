use std::collections::BTreeSet;

use sift_model::formula::TOKEN_INPUT;
use sift_model::onnx::{
    Attribute, Contents, Dimension, Element, External, Graph, NetworkModel, Node, Opset, Setting, Tensor, ValueInfo,
};
use sift_model::weights::Layout;

use crate::pack::PackFault;
use crate::pack::precision::{Precision, halved};
use crate::pack::weights::{PlannedWeights, WEIGHT_FILE, planned, prefix_of};

const PACK_IR: u64 = 8;
const PACK_OPSET: u64 = 17;
pub(crate) const PACK_GRAPH_NAME: &str = "sift";
const UNUSED_BY_DESIGN: &[&str] = &["decoder.bias"];

pub(crate) struct Built {
    pub(crate) graph: Vec<u8>,
    pub(crate) layout: Layout,
    pub(crate) weights: PlannedWeights,
    pub(crate) vocabulary: u32,
}

struct Floats {
    element: Element,
    bytes: Vec<u8>,
}

pub(crate) struct Builder {
    layout: Layout,
    precision: Precision,
    prefix: &'static str,
    needed: BTreeSet<String>,
    nodes: Vec<Node>,
    tensors: Vec<Tensor>,
    counter: usize,
    vocabulary: u32,
}

impl Builder {
    pub(crate) fn new(layout: Layout, precision: Precision) -> Self {
        let prefix = prefix_of(&layout);
        Self {
            layout,
            precision,
            prefix,
            needed: BTreeSet::new(),
            nodes: Vec::new(),
            tensors: Vec::new(),
            counter: 0,
            vocabulary: 0,
        }
    }

    pub(crate) const fn precision(&self) -> Precision {
        self.precision
    }

    pub(crate) fn weight_body(&mut self, name: &str) -> Result<String, PackFault> {
        let effective = format!("{}{name}", self.prefix);
        resolved(&self.layout, &mut self.needed, effective)
    }

    pub(crate) fn weight_plain(&mut self, name: &str) -> Result<String, PackFault> {
        resolved(&self.layout, &mut self.needed, name.to_owned())
    }

    pub(crate) fn weight_optional(&mut self, name: &str) -> Option<String> {
        let held = self.layout.tensor(name).is_some();
        if held {
            self.needed.insert(name.to_owned());
        }
        held.then(|| name.to_owned())
    }

    pub(crate) fn rows(&self, name: &str) -> Option<u64> {
        self.layout.tensor(name).and_then(|tensor| tensor.shape.first().copied())
    }

    pub(crate) fn constant(&mut self, purpose: &str, element: Element, dims: Vec<u64>, bytes: Vec<u8>) -> String {
        let name = fresh_name(&mut self.counter, purpose);
        self.tensors.push(Tensor { name: name.clone(), element, dims, contents: Contents::Raw(bytes) });
        name
    }

    pub(crate) fn constant_float(
        &mut self,
        purpose: &str,
        dims: Vec<u64>,
        values: &[f32],
    ) -> Result<String, PackFault> {
        let floats = float_values(self.precision, purpose, values)?;
        Ok(self.constant(purpose, floats.element, dims, floats.bytes))
    }

    pub(crate) fn operator(&mut self, operator: &str, inputs: &[&str], attributes: Vec<Attribute>) -> String {
        let output = fresh_name(&mut self.counter, "step");
        let node = Node {
            name: output.clone(),
            operator: operator.to_owned(),
            inputs: inputs.iter().map(|input| (*input).to_owned()).collect(),
            outputs: vec![output.clone()],
            attributes,
            domain: String::new(),
        };
        self.nodes.push(node);
        output
    }

    pub(crate) fn finish(self, inputs: Vec<ValueInfo>, outputs: Vec<ValueInfo>) -> Result<Built, PackFault> {
        refuse_biases(&self.layout, &self.needed)?;
        refuse_leftovers(&self.layout, &self.needed)?;
        let planned = planned(&self.layout, &self.needed, self.precision)?;
        let mut tensors = self.tensors;
        for entry in &planned.entries {
            let too_big = PackFault::WeightExtent(entry.name.clone());
            let offset = planned.start.checked_add(entry.offset).ok_or(too_big)?;
            let place = External { location: WEIGHT_FILE.to_owned(), offset, length: entry.length };
            tensors.push(Tensor {
                name: entry.name.clone(),
                element: self.precision.element(),
                dims: entry.recorded.shape.clone(),
                contents: Contents::External(place),
            });
        }
        tensors.sort_by(|left, right| left.name.cmp(&right.name));
        let graph = Graph { name: PACK_GRAPH_NAME.to_owned(), nodes: self.nodes, tensors, inputs, outputs };
        let model = NetworkModel {
            ir_version: PACK_IR,
            opsets: vec![Opset { domain: String::new(), version: PACK_OPSET }],
            graph,
        };
        let bytes = model.encoded()?;
        Ok(Built { graph: bytes, layout: self.layout, weights: planned, vocabulary: self.vocabulary })
    }
}

pub(crate) fn paired(
    builder: &mut Builder,
    operator: &str,
    inputs: &[&str],
    attributes: Vec<Attribute>,
) -> [String; 2] {
    let outputs = [fresh_name(&mut builder.counter, "step"), fresh_name(&mut builder.counter, "step")];
    let node = Node {
        name: outputs.first().cloned().unwrap_or_default(),
        operator: operator.to_owned(),
        inputs: inputs.iter().map(|input| (*input).to_owned()).collect(),
        outputs: outputs.to_vec(),
        attributes,
        domain: String::new(),
    };
    builder.nodes.push(node);
    outputs
}

pub(crate) fn integer(name: &str, value: i64) -> Attribute {
    Attribute { name: name.to_owned(), setting: Setting::Int(value) }
}

pub(crate) fn token_states(builder: &mut Builder, table: &str) -> Result<String, PackFault> {
    let table = builder.weight_body(table)?;
    let rows = builder.rows(&table).ok_or_else(|| PackFault::MissingWeight(table.clone()))?;
    builder.vocabulary = u32::try_from(rows).map_err(|_beyond| PackFault::WeightExtent(table.clone()))?;
    Ok(builder.operator("Gather", &[&table, TOKEN_INPUT], vec![integer("axis", 0)]))
}

fn resolved(layout: &Layout, needed: &mut BTreeSet<String>, name: String) -> Result<String, PackFault> {
    if layout.tensor(&name).is_none() {
        return Err(PackFault::MissingWeight(name));
    }
    needed.insert(name.clone());
    Ok(name)
}

fn refuse_biases(layout: &Layout, needed: &BTreeSet<String>) -> Result<(), PackFault> {
    let beside = needed.iter().filter_map(|name| name.strip_suffix(".weight")).map(|part| format!("{part}.bias"));
    let left = beside.into_iter().find(|bias| !needed.contains(bias) && layout.tensor(bias).is_some());
    left.map_or(Ok(()), |bias| Err(PackFault::Biased(bias)))
}

fn refuse_leftovers(layout: &Layout, needed: &BTreeSet<String>) -> Result<(), PackFault> {
    let used = |name: &String| needed.contains(name) || UNUSED_BY_DESIGN.contains(&name.as_str());
    let left = layout.tensors().iter().map(|tensor| &tensor.name).find(|name| !used(name));
    left.map_or(Ok(()), |name| Err(PackFault::Unused(name.clone())))
}

fn fresh_name(counter: &mut usize, purpose: &str) -> String {
    let name = format!("{purpose}.{}", *counter);
    *counter = counter.saturating_add(1);
    name
}

fn float_values(precision: Precision, purpose: &str, values: &[f32]) -> Result<Floats, PackFault> {
    if !precision.is_half() {
        let bytes = values.iter().flat_map(|value| value.to_le_bytes()).collect();
        return Ok(Floats { element: Element::Float, bytes });
    }
    let mut bytes = Vec::with_capacity(values.len().saturating_mul(2));
    for value in values {
        let bits = halved(*value).ok_or_else(|| PackFault::HalfOverflow(purpose.to_owned()))?;
        bytes.extend(bits.to_le_bytes());
    }
    Ok(Floats { element: Element::Float16, bytes })
}

pub(crate) struct OutputNode<'a> {
    pub(crate) operator: &'a str,
    pub(crate) inputs: &'a [&'a str],
    pub(crate) attributes: Vec<Attribute>,
}

pub(crate) fn write_output(builder: &mut Builder, node: OutputNode<'_>, name: &str) {
    let node = Node {
        name: name.to_owned(),
        operator: node.operator.to_owned(),
        inputs: node.inputs.iter().map(|input| (*input).to_owned()).collect(),
        outputs: vec![name.to_owned()],
        attributes: node.attributes,
        domain: String::new(),
    };
    builder.nodes.push(node);
}

pub(crate) fn output_at(builder: &mut Builder, input: &str, name: &str) -> String {
    let node = Node {
        name: name.to_owned(),
        operator: String::from("Identity"),
        inputs: vec![input.to_owned()],
        outputs: vec![name.to_owned()],
        attributes: Vec::new(),
        domain: String::new(),
    };
    builder.nodes.push(node);
    name.to_owned()
}

pub(crate) fn tokens_input(name: &str) -> ValueInfo {
    let rows = Dimension::Named(String::from("rows"));
    let tokens = Dimension::Named(String::from("tokens"));
    ValueInfo { name: name.to_owned(), element: Element::Int64, shape: vec![rows, tokens] }
}

pub(crate) fn vectors_output(name: &str, width: u64) -> ValueInfo {
    let rows = Dimension::Named(String::from("rows"));
    ValueInfo { name: name.to_owned(), element: Element::Float, shape: vec![rows, Dimension::Fixed(width)] }
}
