use crate::onnx::{
    DIMENSION_VALUE, GRAPH_NODE, GRAPH_OUTPUT, MODEL_GRAPH, Node, SHAPE_DIMENSION, TYPE_TENSOR, TYPE_TENSOR_SHAPE,
    VALUE_INFO_NAME, VALUE_INFO_TYPE, ValueInfo,
};
use crate::protobuf::{Emitter, MessageField, fields};
use crate::unfit::Unfit;

const TORN: &str = "is no network that sift can read: fetch the model anew";

pub struct Graft<'a> {
    pub kept: &'a [&'a str],
    pub nodes: &'a [Node],
    pub outputs: &'a [ValueInfo],
}

pub struct PublishedNetwork<'a> {
    name: &'a str,
    model: Vec<MessageField<'a>>,
    graph: Vec<MessageField<'a>>,
}

fn within(message: &[u8], number: u32) -> Option<&[u8]> {
    fields(message)?.into_iter().rev().find(|field| field.is(number)).map(|field| field.body)
}

fn called(output: &MessageField<'_>, name: &str) -> bool {
    output.is(GRAPH_OUTPUT) && within(output.body, VALUE_INFO_NAME) == Some(name.as_bytes())
}

impl<'a> PublishedNetwork<'a> {
    pub fn read(name: &'a str, bytes: &'a [u8]) -> Result<Self, Unfit> {
        let torn = || Unfit::part(name, TORN);
        let model = fields(bytes).ok_or_else(torn)?;
        let graphs = model.iter().filter(|field| field.is(MODEL_GRAPH)).map(|field| fields(field.body));
        let graph: Vec<MessageField<'a>> =
            graphs.collect::<Option<Vec<Vec<MessageField<'a>>>>>().ok_or_else(torn)?.concat();
        if graph.is_empty() { Err(torn()) } else { Ok(Self { name, model, graph }) }
    }

    fn output(&self, name: &str) -> Result<&MessageField<'a>, Unfit> {
        let lacking = || Unfit::part(self.name, format!("gives no output `{name}`: use another release of the model"));
        self.graph.iter().find(|field| called(field, name)).ok_or_else(lacking)
    }

    pub fn last_side(&self, output: &str) -> Result<Option<u64>, Unfit> {
        let output = self.output(output)?;
        let shape = [VALUE_INFO_TYPE, TYPE_TENSOR, TYPE_TENSOR_SHAPE, SHAPE_DIMENSION, DIMENSION_VALUE];
        let side = shape.iter().try_fold(output.body, |message, number| within(message, *number));
        Ok(side.and_then(|body| MessageField { number: u64::from(DIMENSION_VALUE), whole: body, body }.natural()))
    }

    pub fn grafted(&self, graft: &Graft<'_>) -> Result<Vec<u8>, Unfit> {
        let kept: Vec<&MessageField<'a>> =
            graft.kept.iter().map(|name| self.output(name)).collect::<Result<_, Unfit>>()?;
        let mut graph = Emitter::default();
        self.graph.iter().filter(|field| !field.is(GRAPH_OUTPUT)).for_each(|field| graph.field(field));
        graft.nodes.iter().for_each(|node| graph.message(GRAPH_NODE, &node.encoded()));
        for output in kept {
            graph.field(output);
        }
        graft.outputs.iter().for_each(|output| graph.message(GRAPH_OUTPUT, &output.encoded()));
        let mut model = Emitter::default();
        self.model.iter().filter(|field| !field.is(MODEL_GRAPH)).for_each(|field| model.field(field));
        model.message(MODEL_GRAPH, &graph);
        Ok(model.finish())
    }
}
