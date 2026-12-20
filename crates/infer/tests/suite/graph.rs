use std::path::Path;

use sift_model::onnx::{
    Attribute, Contents, Dimension, Element, Graph, NetworkModel, Node, Opset, Setting, Tensor, ValueInfo,
};

pub(crate) const WORDS: usize = 8;
pub(crate) const WIDTH: usize = 4;
const IR_VERSION: u64 = 8;
const OPSET: u64 = 17;
const STEP: f32 = 0.25;

pub(crate) fn table() -> Vec<Vec<f32>> {
    let mut value = STEP;
    let mut rows = Vec::new();
    for word in 0..WORDS {
        let mut row = Vec::new();
        for place in 0..WIDTH {
            let sign = if word.saturating_add(place).checked_rem(3) == Some(0) { -1.0 } else { 1.0 };
            row.push(sign * value);
            value += STEP;
        }
        rows.push(row);
    }
    rows
}

fn node(operator: &str, inputs: &[&str], output: &str, attributes: Vec<Attribute>) -> Node {
    Node {
        name: output.to_owned(),
        operator: operator.to_owned(),
        inputs: inputs.iter().map(|input| (*input).to_owned()).collect(),
        outputs: vec![output.to_owned()],
        attributes,
    }
}

fn tensor(name: &str, element: Element, dims: Vec<u64>, bytes: Vec<u8>) -> Tensor {
    Tensor { name: name.to_owned(), element, dims, contents: Contents::Raw(bytes) }
}

fn tokens(name: &str) -> ValueInfo {
    let shape = vec![Dimension::Named("rows".to_owned()), Dimension::Named("tokens".to_owned())];
    ValueInfo { name: name.to_owned(), element: Element::Int64, shape }
}

fn int(name: &str, value: i64) -> Attribute {
    Attribute { name: name.to_owned(), setting: Setting::Int(value) }
}

pub(crate) fn mean_pooled() -> Result<NetworkModel, Box<dyn std::error::Error>> {
    let floats: Vec<u8> = table().iter().flatten().flat_map(|value| value.to_le_bytes()).collect();
    let tensors = vec![
        tensor("table", Element::Float, vec![u64::try_from(WORDS)?, u64::try_from(WIDTH)?], floats),
        tensor("last", Element::Int64, vec![1], 2_i64.to_le_bytes().to_vec()),
        tensor("tokens_axis", Element::Int64, vec![1], 1_i64.to_le_bytes().to_vec()),
    ];
    let nodes = vec![
        node("Gather", &["table", "input_ids"], "gathered", Vec::new()),
        node("Cast", &["attention_mask"], "present", vec![int("to", 1)]),
        node("Unsqueeze", &["present", "last"], "present3", Vec::new()),
        node("Mul", &["gathered", "present3"], "masked", Vec::new()),
        node("ReduceSum", &["masked", "tokens_axis"], "summed", vec![int("keepdims", 0)]),
        node("ReduceSum", &["present", "tokens_axis"], "counted", vec![int("keepdims", 1)]),
        node("Div", &["summed", "counted"], "mean", Vec::new()),
        node(
            "ReduceL2",
            &["mean"],
            "norm",
            vec![Attribute { name: "axes".to_owned(), setting: Setting::Ints(vec![1]) }, int("keepdims", 1)],
        ),
        node("Div", &["mean", "norm"], "vectors", Vec::new()),
    ];
    let shape = vec![Dimension::Named("rows".to_owned()), Dimension::Fixed(u64::try_from(WIDTH)?)];
    let graph = Graph {
        name: "mean_pooled".to_owned(),
        nodes,
        tensors,
        inputs: vec![tokens("input_ids"), tokens("attention_mask")],
        outputs: vec![ValueInfo { name: "vectors".to_owned(), element: Element::Float, shape }],
    };
    Ok(NetworkModel { ir_version: IR_VERSION, opsets: vec![Opset { domain: String::new(), version: OPSET }], graph })
}

pub(crate) fn written(folder: &Path) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    let path = folder.join("mean_pooled.onnx");
    std::fs::write(&path, mean_pooled()?.encoded()?)?;
    Ok(path)
}

pub(crate) fn expected(row: &[u32]) -> Result<Vec<f32>, Box<dyn std::error::Error>> {
    let table = table();
    let mut sum = [0.0_f32; WIDTH];
    for id in row {
        let Some(found) = table.get(usize::try_from(*id)?) else { return Err("an id beyond the table".into()) };
        sum.iter_mut().zip(found).for_each(|(total, value)| *total += value);
    }
    let count = f32::from(u16::try_from(row.len())?);
    let mean: Vec<f32> = sum.iter().map(|total| total / count).collect();
    let norm = mean.iter().map(|value| value * value).sum::<f32>().sqrt();
    Ok(mean.iter().map(|value| value / norm).collect())
}
