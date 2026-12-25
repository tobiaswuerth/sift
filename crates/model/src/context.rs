use crate::onnx::{Attribute, Flaw, Graph, NetworkModel, Node, Opset, Setting, ValueInfo};

const CONTEXT_IR_VERSION: u64 = 10;
const CONTEXT_OPSET_VERSION: u64 = 17;
const CONTEXT_PROVIDER_DOMAIN: &str = "com.microsoft";
const CONTEXT_PROVIDER_OPSET: u64 = 1;
const EPCONTEXT_OPERATOR: &str = "EPContext";
const TENSORRT_SOURCE: &str = "TensorrtExecutionProvider";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextModel {
    pub name: String,
    pub inputs: Vec<ValueInfo>,
    pub outputs: Vec<ValueInfo>,
    pub engine: String,
    pub hardware: String,
    pub model: String,
}

impl ContextModel {
    pub fn encoded(&self) -> Result<Vec<u8>, Flaw> {
        let node = Node {
            name: self.name.clone(),
            operator: String::from(EPCONTEXT_OPERATOR),
            inputs: self.inputs.iter().map(|input| input.name.clone()).collect(),
            outputs: self.outputs.iter().map(|output| output.name.clone()).collect(),
            attributes: self.attributes().into(),
            domain: String::from(CONTEXT_PROVIDER_DOMAIN),
        };
        let graph = Graph {
            name: self.name.clone(),
            nodes: vec![node],
            tensors: Vec::new(),
            inputs: self.inputs.clone(),
            outputs: self.outputs.clone(),
        };
        let opsets = vec![
            Opset { domain: String::new(), version: CONTEXT_OPSET_VERSION },
            Opset { domain: String::from(CONTEXT_PROVIDER_DOMAIN), version: CONTEXT_PROVIDER_OPSET },
        ];
        NetworkModel { ir_version: CONTEXT_IR_VERSION, opsets, graph }.encoded()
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
}
