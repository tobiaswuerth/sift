use std::collections::BTreeSet;

use sift_model::onnx::{
    Attribute, Contents, Dimension, Element, External, Graph, NetworkModel, Node, Opset, Tensor, ValueInfo,
};
use sift_model::weights::Layout;

use crate::pack::PackFault;
use crate::pack::weights::{PlannedWeights, WEIGHT_FILE, planned, prefix_of};

const PACK_IR: u64 = 8;
const PACK_OPSET: u64 = 17;
const PACK_GRAPH_NAME: &str = "sift";

pub(crate) const PACK_TOKENS_INPUT: &str = "input_ids";
pub(crate) const PACK_MASK_INPUT: &str = "attention_mask";

pub(crate) struct Built {
    pub(crate) graph: Vec<u8>,
    pub(crate) layout: Layout,
    pub(crate) weights: PlannedWeights,
}

pub(crate) struct Builder {
    layout: Layout,
    prefix: &'static str,
    needed: BTreeSet<String>,
    nodes: Vec<Node>,
    tensors: Vec<Tensor>,
    counter: usize,
}

impl Builder {
    pub(crate) fn new(layout: Layout) -> Self {
        let prefix = prefix_of(&layout);
        Self { layout, prefix, needed: BTreeSet::new(), nodes: Vec::new(), tensors: Vec::new(), counter: 0 }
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

    pub(crate) fn weight_shape(&self, name: &str) -> Option<Vec<u64>> {
        self.layout.tensor(name).map(|tensor| tensor.shape.clone())
    }

    fn fresh(&mut self, purpose: &str) -> String {
        let name = format!("{purpose}.{}", self.counter);
        self.counter = self.counter.saturating_add(1);
        name
    }

    pub(crate) fn constant(&mut self, purpose: &str, element: Element, dims: Vec<u64>, bytes: Vec<u8>) -> String {
        let name = self.fresh(purpose);
        self.tensors.push(Tensor { name: name.clone(), element, dims, contents: Contents::Raw(bytes) });
        name
    }

    pub(crate) fn operator(&mut self, operator: &str, inputs: &[&str], attributes: Vec<Attribute>) -> String {
        let output = self.fresh("step");
        let node = Node {
            name: output.clone(),
            operator: operator.to_owned(),
            inputs: inputs.iter().map(|input| (*input).to_owned()).collect(),
            outputs: vec![output.clone()],
            attributes,
        };
        self.nodes.push(node);
        output
    }

    pub(crate) fn output_at(&mut self, input: &str, name: &str) -> String {
        let node = Node {
            name: name.to_owned(),
            operator: String::from("Identity"),
            inputs: vec![input.to_owned()],
            outputs: vec![name.to_owned()],
            attributes: Vec::new(),
        };
        self.nodes.push(node);
        name.to_owned()
    }

    pub(crate) fn finish(self, name: &str, inputs: Vec<ValueInfo>, output: ValueInfo) -> Result<Built, PackFault> {
        let planned = planned(&self.layout, &self.needed)?;
        let mut tensors = self.tensors;
        for entry in &planned.entries {
            let offset =
                planned.start.checked_add(entry.offset).ok_or_else(|| PackFault::WeightExtent(entry.name.clone()))?;
            let place = External { location: WEIGHT_FILE.to_owned(), offset, length: entry.length };
            tensors.push(Tensor {
                name: entry.name.clone(),
                element: Element::Float,
                dims: entry.recorded.shape.clone(),
                contents: Contents::External(place),
            });
        }
        tensors.sort_by(|left, right| left.name.cmp(&right.name));
        let graph =
            Graph { name: PACK_GRAPH_NAME.to_owned(), nodes: self.nodes, tensors, inputs, outputs: vec![output] };
        let model = NetworkModel {
            ir_version: PACK_IR,
            opsets: vec![Opset { domain: String::new(), version: PACK_OPSET }],
            graph,
        };
        let bytes = model.encoded().map_err(|flaw| PackFault::Graph { graph: name.to_owned(), flaw })?;
        Ok(Built { graph: bytes, layout: self.layout, weights: planned })
    }
}

fn resolved(layout: &Layout, needed: &mut BTreeSet<String>, name: String) -> Result<String, PackFault> {
    if layout.tensor(&name).is_none() {
        return Err(PackFault::MissingWeight(name));
    }
    needed.insert(name.clone());
    Ok(name)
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
