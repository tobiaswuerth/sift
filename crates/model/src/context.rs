use crate::onnx::{
    Attribute, GRAPH_INPUT, GRAPH_NAME, GRAPH_NODE, GRAPH_OUTPUT, MODEL_GRAPH, MODEL_IR_VERSION, MODEL_OPSET_IMPORT,
    NODE_ATTRIBUTE, NODE_INPUT, NODE_NAME, NODE_OPERATOR, NODE_OUTPUT, OPSET_DOMAIN, OPSET_VERSION, Setting, ValueInfo,
};
use crate::protobuf::Emitter;

const CONTEXT_IR_VERSION: u64 = 10;
const CONTEXT_OPSET_VERSION: u64 = 17;
const CONTEXT_PROVIDER_DOMAIN: &str = "com.microsoft";
const CONTEXT_PROVIDER_OPSET: u64 = 1;
const CONTEXT_NODE_DOMAIN: u32 = 7;
const EPCONTEXT_OPERATOR: &str = "EPContext";
const TENSORRT_SOURCE: &str = "TensorrtExecutionProvider";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextModel {
    pub name: String,
    pub inputs: Vec<ValueInfo>,
    pub output: ValueInfo,
    pub engine: String,
    pub hardware: String,
    pub model: String,
}

impl ContextModel {
    #[must_use]
    pub fn encoded(&self) -> Vec<u8> {
        let node = self.node();
        let graph = self.graph(&node);
        let mut writer = Emitter::default();
        writer.natural(MODEL_IR_VERSION, CONTEXT_IR_VERSION);
        writer.message(MODEL_GRAPH, &graph);
        writer.message(MODEL_OPSET_IMPORT, &opset("", CONTEXT_OPSET_VERSION));
        writer.message(MODEL_OPSET_IMPORT, &opset(CONTEXT_PROVIDER_DOMAIN, CONTEXT_PROVIDER_OPSET));
        writer.finish()
    }

    fn node(&self) -> Emitter {
        let mut writer = Emitter::default();
        self.inputs.iter().for_each(|input| writer.text(NODE_INPUT, &input.name));
        writer.text(NODE_OUTPUT, &self.output.name);
        writer.text(NODE_NAME, &self.name);
        writer.text(NODE_OPERATOR, EPCONTEXT_OPERATOR);
        for attribute in self.attributes() {
            writer.message(NODE_ATTRIBUTE, &attribute.encoded());
        }
        writer.text(CONTEXT_NODE_DOMAIN, CONTEXT_PROVIDER_DOMAIN);
        writer
    }

    fn attributes(&self) -> [Attribute; 5] {
        [
            Attribute { name: String::from("embed_mode"), setting: Setting::Int(0) },
            Attribute { name: String::from("ep_cache_context"), setting: Setting::Text(self.engine.clone()) },
            Attribute { name: String::from("hardware_architecture"), setting: Setting::Text(self.hardware.clone()) },
            Attribute { name: String::from("onnx_model_filename"), setting: Setting::Text(self.model.clone()) },
            Attribute { name: String::from("source"), setting: Setting::Text(String::from(TENSORRT_SOURCE)) },
        ]
    }

    fn graph(&self, node: &Emitter) -> Emitter {
        let mut writer = Emitter::default();
        writer.message(GRAPH_NODE, node);
        writer.text(GRAPH_NAME, &self.name);
        self.inputs.iter().for_each(|input| writer.message(GRAPH_INPUT, &input.encoded()));
        writer.message(GRAPH_OUTPUT, &self.output.encoded());
        writer
    }
}

fn opset(domain: &str, version: u64) -> Emitter {
    let mut writer = Emitter::default();
    writer.text(OPSET_DOMAIN, domain);
    writer.natural(OPSET_VERSION, version);
    writer
}
