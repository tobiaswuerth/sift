use std::error::Error;
use std::fs;
use std::path::Path;

use sift_model::onnx::{
    Attribute, Contents, Dimension, Element, Graph, NetworkModel, Node, Opset, Setting, Tensor, ValueInfo,
};

use crate::tiny::Made;

pub const TINY_LETTERS: [&str; 6] = ["a", "b", "c", " ", "-", "d"];
pub const TINY_CLASSES: usize = 8;
pub const LETTER_WIDE: usize = 12;
pub const LETTER_TALL: usize = 16;
const FIRST_LETTER: usize = 2;
const TONE_STEP: usize = 28;
pub const LINE_REACH: f32 = 4.0;
const LEAST_DARK: f32 = 0.05;
const SHARPNESS: f32 = 100.0;
pub const TONES_A_CLASS: f32 = 10.75;
const NEARNESS: f32 = -50.0;
const UNEVENNESS: f32 = 1.0e5;
const FRAME: i64 = 4;
const STRIP: i64 = 64;
const BLANK_TONE: u8 = 255;
const TINY_IR: u64 = 8;
const TINY_OPSET: u64 = 17;

pub struct LinePut<'a> {
    pub text: &'a str,
    pub left: usize,
    pub top: usize,
}

fn letter_tone(letter: char) -> u8 {
    let place = TINY_LETTERS.iter().position(|known| known.starts_with(letter)).unwrap_or(0);
    let darker = place.saturating_add(FIRST_LETTER).saturating_mul(TONE_STEP);
    BLANK_TONE.saturating_sub(u8::try_from(darker).unwrap_or(BLANK_TONE))
}

impl LinePut<'_> {
    fn tone(&self, row: usize, column: usize) -> Option<u8> {
        let (down, along) = (row.checked_sub(self.top)?, column.checked_sub(self.left)?);
        let letter = self.text.chars().nth(along.div_euclid(LETTER_WIDE))?;
        (down < LETTER_TALL).then(|| letter_tone(letter))
    }
}

#[must_use]
pub fn lined_page(height: usize, width: usize, lines: &[LinePut<'_>]) -> Vec<u8> {
    let dots = (0..height).flat_map(|row| (0..width).map(move |column| [row, column]));
    let tone = |[row, column]: [usize; 2]| lines.iter().find_map(|line| line.tone(row, column)).unwrap_or(BLANK_TONE);
    dots.flat_map(|dot| [tone(dot); 3]).collect()
}

fn named(name: &str) -> Dimension {
    Dimension::Named(name.to_owned())
}

fn ints(name: &str, values: &[i64]) -> Attribute {
    Attribute { name: name.to_owned(), setting: Setting::Ints(values.to_vec()) }
}

fn concat_axis() -> Attribute {
    Attribute { name: "axis".to_owned(), setting: Setting::Int(1) }
}

fn pooled(sides: [i64; 2]) -> Vec<Attribute> {
    vec![ints("kernel_shape", &sides), ints("strides", &sides)]
}

fn node(operator: &str, inputs: &[&str], output: &str, attributes: Vec<Attribute>) -> Node {
    Node {
        name: format!("make_{output}"),
        operator: operator.to_owned(),
        inputs: inputs.iter().map(|input| (*input).to_owned()).collect(),
        outputs: vec![output.to_owned()],
        attributes,
        domain: String::new(),
    }
}

fn floats(name: &str, dims: &[u64], values: &[f32]) -> Tensor {
    let bytes = values.iter().flat_map(|value| value.to_le_bytes()).collect();
    Tensor { name: name.to_owned(), element: Element::Float, dims: dims.to_vec(), contents: Contents::Raw(bytes) }
}

fn value(name: &str, element: Element, shape: Vec<Dimension>) -> ValueInfo {
    ValueInfo { name: name.to_owned(), element, shape }
}

fn save_graph(path: &Path, graph: Graph) -> Made {
    let opsets = vec![Opset { domain: String::new(), version: TINY_OPSET }];
    let network = NetworkModel { ir_version: TINY_IR, opsets, graph };
    Ok(fs::write(path, network.encoded()?)?)
}

fn detector(reach: f32) -> Graph {
    let plane = |name: &str, channels: u64| {
        let shape =
            vec![named("pages"), Dimension::Fixed(channels), named(&format!("{name}_tall")), named("half_wide")];
        value(name, Element::Float, shape)
    };
    let sheet = vec![named("pages"), Dimension::Fixed(1), named("tall"), named("wide")];
    Graph {
        name: "tiny_detector".to_owned(),
        nodes: vec![
            node("AveragePool", &["x"], "ink", pooled([2, 2])),
            node("Sub", &["ink", "least"], "darker", Vec::new()),
            node("Mul", &["darker", "sharpness"], "seg", Vec::new()),
            node("Concat", &["ink", "ink"], "twice", vec![concat_axis()]),
            node("Mul", &["twice", "nothing"], "level", Vec::new()),
            node("Add", &["level", "reach"], "dist", Vec::new()),
        ],
        tensors: vec![
            floats("least", &[1], &[LEAST_DARK]),
            floats("sharpness", &[1], &[SHARPNESS]),
            floats("nothing", &[1], &[0.0]),
            floats("reach", &[1], &[reach]),
        ],
        inputs: vec![value("x", Element::Float, sheet)],
        outputs: vec![plane("seg", 1), plane("dist", 2), plane("level", 2)],
    }
}

fn recogniser() -> Graph {
    let centres: Vec<f32> = (0_u8..8).map(f32::from).collect();
    let blank: Vec<f32> = (0..TINY_CLASSES).map(|class| if class == 0 { UNEVENNESS } else { 0.0 }).collect();
    let row_shape: Vec<u8> = [0_i64, -1, 1].iter().flat_map(|side| side.to_le_bytes()).collect();
    let rows =
        Tensor { name: "rows".to_owned(), element: Element::Int64, dims: vec![3], contents: Contents::Raw(row_shape) };
    let strips = vec![named("strips"), Dimension::Fixed(1), Dimension::Fixed(64), named("wide")];
    let letters = vec![named("strips"), named("frames"), Dimension::Fixed(8)];
    Graph {
        name: "tiny_recogniser".to_owned(),
        nodes: vec![
            node("AveragePool", &["x"], "columns", pooled([STRIP, 1])),
            node("MaxPool", &["columns"], "darkest", pooled([1, FRAME])),
            node("Neg", &["columns"], "light", Vec::new()),
            node("MaxPool", &["light"], "lightest", pooled([1, FRAME])),
            node("Add", &["darkest", "lightest"], "spread", Vec::new()),
            node("Reshape", &["spread", "rows"], "uneven", Vec::new()),
            node("Reshape", &["darkest", "rows"], "even", Vec::new()),
            node("Mul", &["even", "tones"], "tone", Vec::new()),
            node("Sub", &["tone", "centres"], "apart", Vec::new()),
            node("Mul", &["apart", "apart"], "square", Vec::new()),
            node("Mul", &["square", "nearness"], "near", Vec::new()),
            node("Mul", &["uneven", "blank"], "between", Vec::new()),
            node("Add", &["near", "between"], "lg", Vec::new()),
            node("Identity", &["w"], "ln", Vec::new()),
        ],
        tensors: vec![
            rows,
            floats("tones", &[1], &[TONES_A_CLASS]),
            floats("centres", &[1, 1, 8], &centres),
            floats("nearness", &[1], &[NEARNESS]),
            floats("blank", &[1, 1, 8], &blank),
        ],
        inputs: vec![value("x", Element::Float, strips), value("w", Element::Int64, vec![named("strips")])],
        outputs: vec![value("lg", Element::Float, letters), value("ln", Element::Int64, vec![named("strips")])],
    }
}

pub fn published_lines(folder: &Path, reach: f32) -> Result<(), Box<dyn Error>> {
    let graphs = folder.join("onnx");
    fs::create_dir_all(&graphs)?;
    fs::write(folder.join("config.json"), "{\"model_type\":\"pleias-ocr\"}")?;
    let manifest =
        "{\"models\":{\"det\":\"det.onnx\",\"rec_base\":\"rec.onnx\"},\"configs\":{\"vocabs\":\"vocabs.json\"}}";
    fs::write(graphs.join("manifest.json"), manifest)?;
    let letters: Vec<String> = TINY_LETTERS.iter().map(|letter| format!("\"{letter}\"")).collect();
    fs::write(graphs.join("vocabs.json"), format!("{{\"other\":[],\"base\":[{}]}}", letters.join(",")))?;
    save_graph(&graphs.join("det.onnx"), detector(reach))?;
    save_graph(&graphs.join("rec.onnx"), recogniser())
}
