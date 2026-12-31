use sift_model::onnx::{
    Attribute, Contents, Dimension, Element, Graph, NetworkModel, Node, Opset, Setting, Tensor, ValueInfo,
};

pub(crate) const WORDS: usize = 8;
pub(crate) const WIDTH: usize = 4;
const IR_VERSION: u64 = 8;
const OPSET: u64 = 17;
const STEP: f32 = 0.25;

#[derive(Clone, Copy)]
enum Flavour {
    Embedding,
    Ranking,
    Poisoned,
    Flat,
    Bent,
    Whole,
    Loose,
    Stretched,
    Counted,
    Leaning,
    Crowded,
    Lonely,
    Hollow,
    Forlorn,
    Silent,
    Void,
}

struct Baked {
    nodes: Vec<Node>,
    name: &'static str,
    element: Element,
    shape: Vec<Dimension>,
}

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
        domain: String::new(),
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

fn masked_nodes() -> Vec<Node> {
    vec![
        node("Gather", &["table", "input_ids"], "gathered", Vec::new()),
        node("Cast", &["attention_mask"], "present", vec![int("to", 1)]),
        node("Unsqueeze", &["present", "last"], "present3", Vec::new()),
        node("Mul", &["gathered", "present3"], "masked", Vec::new()),
    ]
}

fn embedding_nodes() -> Vec<Node> {
    let mut nodes = masked_nodes();
    nodes.extend([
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
    ]);
    nodes
}

fn loose_nodes() -> Vec<Node> {
    let mut nodes = masked_nodes();
    nodes.extend([
        node("ReduceSum", &["masked", "tokens_axis"], "summed", vec![int("keepdims", 0)]),
        node("ReduceSum", &["present", "tokens_axis"], "counted", vec![int("keepdims", 1)]),
        node("Div", &["summed", "counted"], "loose", Vec::new()),
    ]);
    nodes
}

fn counted_nodes() -> Vec<Node> {
    let along = Attribute { name: "axes".to_owned(), setting: Setting::Ints(vec![1]) };
    vec![
        node("Shape", &["attention_mask"], "shape", Vec::new()),
        node("Gather", &["shape", "tokens_axis"], "columns", Vec::new()),
        node("Cast", &["columns"], "columns_real", vec![int("to", 1)]),
        node("Cast", &["attention_mask"], "present", vec![int("to", 1)]),
        node("Mul", &["present", "zero"], "nothing", Vec::new()),
        node("Add", &["nothing", "columns_real"], "spread", Vec::new()),
        node("ReduceMax", &["spread"], "counted", vec![along, int("keepdims", 1)]),
    ]
}

fn loose_baked() -> Result<Baked, Box<dyn std::error::Error>> {
    let shape = vec![Dimension::Named("rows".to_owned()), Dimension::Fixed(u64::try_from(WIDTH)?)];
    Ok(Baked { nodes: loose_nodes(), name: "loose", element: Element::Float, shape })
}

fn stretched_baked() -> Result<Baked, Box<dyn std::error::Error>> {
    let mut nodes = embedding_nodes();
    nodes.push(node("Mul", &["vectors", "counted"], "stretched", Vec::new()));
    let shape = vec![Dimension::Named("rows".to_owned()), Dimension::Fixed(u64::try_from(WIDTH)?)];
    Ok(Baked { nodes, name: "stretched", element: Element::Float, shape })
}

fn one_a_row() -> Vec<Dimension> {
    vec![Dimension::Named("rows".to_owned()), Dimension::Fixed(1)]
}

fn scored_nodes(output: &str) -> Vec<Node> {
    let mut nodes = masked_nodes();
    nodes.extend([
        node("ReduceSum", &["masked", "tokens_axis"], "summed", vec![int("keepdims", 0)]),
        node("ReduceSum", &["summed", "tokens_axis"], output, vec![int("keepdims", 1)]),
    ]);
    nodes
}

fn hollow_baked() -> Baked {
    let mut nodes = scored_nodes("whole");
    nodes.push(node("Div", &["whole", "whole"], "hollow", Vec::new()));
    Baked { nodes, name: "hollow", element: Element::Float, shape: one_a_row() }
}

fn by_the_others(input: &str, output: &str) -> Vec<Node> {
    vec![
        node("Shape", &["attention_mask"], "shape", Vec::new()),
        node("Sub", &["tokens_axis", "tokens_axis"], "rows_axis", Vec::new()),
        node("Gather", &["shape", "rows_axis"], "held", Vec::new()),
        node("Sub", &["held", "tokens_axis"], "others", Vec::new()),
        node("Cast", &["others"], "others_real", vec![int("to", 1)]),
        node("Div", &[input, "others_real"], output, Vec::new()),
    ]
}

fn lonely_baked() -> Result<Baked, Box<dyn std::error::Error>> {
    let mut nodes = embedding_nodes();
    nodes.extend(by_the_others("vectors", "lonely"));
    let shape = vec![Dimension::Named("rows".to_owned()), Dimension::Fixed(u64::try_from(WIDTH)?)];
    Ok(Baked { nodes, name: "lonely", element: Element::Float, shape })
}

fn silent_baked() -> Result<Baked, Box<dyn std::error::Error>> {
    let mut nodes = embedding_nodes();
    nodes.extend([
        node("ReduceMax", &["input_ids"], "highest", vec![along_tokens(), int("keepdims", 1)]),
        node("Div", &["highest", "last"], "spoken", Vec::new()),
        node("Cast", &["spoken"], "spoken_real", vec![int("to", 1)]),
        node("Min", &["spoken_real", "one"], "heard", Vec::new()),
        node("Div", &["heard", "heard"], "whole", Vec::new()),
        node("Mul", &["vectors", "whole"], "silent", Vec::new()),
    ]);
    let shape = vec![Dimension::Named("rows".to_owned()), Dimension::Fixed(u64::try_from(WIDTH)?)];
    Ok(Baked { nodes, name: "silent", element: Element::Float, shape })
}

fn void_baked() -> Baked {
    let mut nodes = embedding_nodes();
    nodes.push(node("Sub", &["tokens_axis", "tokens_axis"], "start", Vec::new()));
    nodes.push(node("Slice", &["vectors", "start", "start", "tokens_axis"], "void", Vec::new()));
    let shape = vec![Dimension::Named("rows".to_owned()), Dimension::Fixed(0)];
    Baked { nodes, name: "void", element: Element::Float, shape }
}

fn along_tokens() -> Attribute {
    Attribute { name: "axes".to_owned(), setting: Setting::Ints(vec![1]) }
}

fn forlorn_baked() -> Baked {
    let mut nodes = scored_nodes("whole");
    nodes.extend(by_the_others("whole", "shared"));
    nodes.extend([
        node("Sub", &["others_real", "one"], "spare", Vec::new()),
        node("Div", &["whole", "spare"], "forlorn", Vec::new()),
    ]);
    Baked { nodes, name: "forlorn", element: Element::Float, shape: one_a_row() }
}

fn leaning_baked() -> Baked {
    let mut nodes = counted_nodes();
    nodes.extend([
        node("Sub", &["counted", "counted"], "level", Vec::new()),
        node("Add", &["level", "one"], "upright", Vec::new()),
        node("Concat", &["counted", "upright"], "leant", vec![int("axis", 1)]),
        node("ReduceL2", &["leant"], "norm", vec![along_tokens(), int("keepdims", 1)]),
        node("Div", &["leant", "norm"], "leaning", Vec::new()),
    ]);
    let shape = vec![Dimension::Named("rows".to_owned()), Dimension::Fixed(2)];
    Baked { nodes, name: "leaning", element: Element::Float, shape }
}

fn crowded_baked() -> Baked {
    let mut nodes = counted_nodes();
    nodes.extend([
        node("Sub", &["tokens_axis", "tokens_axis"], "rows_axis", Vec::new()),
        node("ReduceSum", &["counted", "rows_axis"], "whole_call", vec![int("keepdims", 1)]),
        node("Mul", &["counted", "zero"], "none_a_row", Vec::new()),
        node("Add", &["none_a_row", "whole_call"], "crowded", Vec::new()),
    ]);
    Baked { nodes, name: "crowded", element: Element::Float, shape: one_a_row() }
}

fn counted_baked() -> Baked {
    let shape = vec![Dimension::Named("rows".to_owned()), Dimension::Fixed(1)];
    Baked { nodes: counted_nodes(), name: "counted", element: Element::Float, shape }
}

fn baked(flavour: Flavour) -> Result<Baked, Box<dyn std::error::Error>> {
    let rows = || Dimension::Named("rows".to_owned());
    let real = Element::Float;
    match flavour {
        Flavour::Embedding => Ok(Baked {
            nodes: embedding_nodes(),
            name: "vectors",
            element: real,
            shape: vec![rows(), Dimension::Fixed(u64::try_from(WIDTH)?)],
        }),
        Flavour::Ranking => {
            Ok(Baked { nodes: scored_nodes("scores"), name: "scores", element: real, shape: one_a_row() })
        }
        Flavour::Poisoned => {
            let mut nodes = embedding_nodes();
            nodes.push(node("Div", &["vectors", "zero"], "poisoned", Vec::new()));
            let shape = vec![rows(), Dimension::Fixed(u64::try_from(WIDTH)?)];
            Ok(Baked { nodes, name: "poisoned", element: real, shape })
        }
        Flavour::Flat => {
            let mut nodes = masked_nodes();
            nodes.extend([
                node("ReduceSum", &["masked", "tokens_axis"], "summed", vec![int("keepdims", 0)]),
                node("ReduceSum", &["summed", "tokens_axis"], "flat", vec![int("keepdims", 0)]),
            ]);
            Ok(Baked { nodes, name: "flat", element: real, shape: vec![rows()] })
        }
        Flavour::Bent => {
            let mut nodes = embedding_nodes();
            nodes.push(node("Unsqueeze", &["vectors", "tokens_axis"], "bent", Vec::new()));
            let shape = vec![rows(), Dimension::Fixed(1), Dimension::Fixed(u64::try_from(WIDTH)?)];
            Ok(Baked { nodes, name: "bent", element: real, shape })
        }
        Flavour::Whole => {
            let nodes = vec![node("Identity", &["input_ids"], "whole", Vec::new())];
            let shape = vec![rows(), Dimension::Named("tokens".to_owned())];
            Ok(Baked { nodes, name: "whole", element: Element::Int64, shape })
        }
        Flavour::Loose => loose_baked(),
        Flavour::Stretched => stretched_baked(),
        Flavour::Lonely => lonely_baked(),
        Flavour::Counted => Ok(counted_baked()),
        Flavour::Leaning => Ok(leaning_baked()),
        Flavour::Crowded => Ok(crowded_baked()),
        Flavour::Hollow => Ok(hollow_baked()),
        Flavour::Forlorn => Ok(forlorn_baked()),
        Flavour::Silent => silent_baked(),
        Flavour::Void => Ok(void_baked()),
    }
}

fn model(flavour: Flavour) -> Result<NetworkModel, Box<dyn std::error::Error>> {
    let floats: Vec<u8> = table().iter().flatten().flat_map(|value| value.to_le_bytes()).collect();
    let tensors = vec![
        tensor("table", Element::Float, vec![u64::try_from(WORDS)?, u64::try_from(WIDTH)?], floats),
        tensor("last", Element::Int64, vec![1], 2_i64.to_le_bytes().to_vec()),
        tensor("tokens_axis", Element::Int64, vec![1], 1_i64.to_le_bytes().to_vec()),
        tensor("one", Element::Float, vec![1], 1.0_f32.to_le_bytes().to_vec()),
        tensor("zero", Element::Float, vec![1], 0.0_f32.to_le_bytes().to_vec()),
    ];
    let Baked { nodes, name, element, shape } = baked(flavour)?;
    let graph = Graph {
        name: "mean_pooled".to_owned(),
        nodes,
        tensors,
        inputs: vec![tokens("input_ids"), tokens("attention_mask")],
        outputs: vec![ValueInfo { name: name.to_owned(), element, shape }],
    };
    Ok(NetworkModel { ir_version: IR_VERSION, opsets: vec![Opset { domain: String::new(), version: OPSET }], graph })
}

pub(crate) fn pooled() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    Ok(model(Flavour::Embedding)?.encoded()?)
}

pub(crate) fn scored() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    Ok(model(Flavour::Ranking)?.encoded()?)
}

pub(crate) fn poisoned() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    Ok(model(Flavour::Poisoned)?.encoded()?)
}

pub(crate) fn flat() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    Ok(model(Flavour::Flat)?.encoded()?)
}

pub(crate) fn bent() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    Ok(model(Flavour::Bent)?.encoded()?)
}

pub(crate) fn whole() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    Ok(model(Flavour::Whole)?.encoded()?)
}

pub(crate) fn loose() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    Ok(model(Flavour::Loose)?.encoded()?)
}

pub(crate) fn stretched() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    Ok(model(Flavour::Stretched)?.encoded()?)
}

pub(crate) fn lonely() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    Ok(model(Flavour::Lonely)?.encoded()?)
}

pub(crate) fn counted() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    Ok(model(Flavour::Counted)?.encoded()?)
}

pub(crate) fn leaning() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    Ok(model(Flavour::Leaning)?.encoded()?)
}

pub(crate) fn crowded() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    Ok(model(Flavour::Crowded)?.encoded()?)
}

pub(crate) fn hollow() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    Ok(model(Flavour::Hollow)?.encoded()?)
}

pub(crate) fn forlorn() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    Ok(model(Flavour::Forlorn)?.encoded()?)
}

pub(crate) fn silent() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    Ok(model(Flavour::Silent)?.encoded()?)
}

pub(crate) fn void() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    Ok(model(Flavour::Void)?.encoded()?)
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

pub(crate) fn expected_score(row: &[u32]) -> Result<f32, Box<dyn std::error::Error>> {
    let table = table();
    let mut total = 0.0_f32;
    for id in row {
        let Some(found) = table.get(usize::try_from(*id)?) else { return Err("an id beyond the table".into()) };
        total += found.iter().sum::<f32>();
    }
    Ok(total)
}
