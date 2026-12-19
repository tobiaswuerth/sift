use std::fmt::Write as _;
use std::path::Path;

use sift_model::onnx::{
    Attribute, Contents, Dimension, Element, External, Flaw, Graph, NetworkModel, Node, Opset, Setting, Tensor,
    ValueInfo,
};
use sift_testkit::golden::assert_golden;

use crate::reader::{Content, Tested, fields, inner, messages, numbered, sole, text, unsigned};

const CRATE: &str = env!("CARGO_MANIFEST_DIR");
const IR_VERSION: u64 = 8;
const OPSET: u64 = 17;
const FLOAT: u64 = 1;
const INT64: u64 = 7;
const EXTERNAL: u64 = 1;

fn name(word: &str) -> String {
    word.to_owned()
}

fn signal(word: &str) -> ValueInfo {
    ValueInfo {
        name: name(word),
        element: Element::Float,
        shape: vec![Dimension::Named(name("batch")), Dimension::Fixed(4)],
    }
}

fn node(operator: &str, inputs: &[&str], outputs: &[&str]) -> Node {
    Node {
        name: format!("{operator}-{}", outputs.join("-")),
        operator: name(operator),
        inputs: inputs.iter().map(|word| name(word)).collect(),
        outputs: outputs.iter().map(|word| name(word)).collect(),
        attributes: Vec::new(),
    }
}

fn model(graph: Graph) -> NetworkModel {
    NetworkModel { ir_version: IR_VERSION, opsets: vec![Opset { domain: String::new(), version: OPSET }], graph }
}

fn graph(nodes: Vec<Node>, inputs: &[&str], outputs: &[&str]) -> Graph {
    Graph {
        name: name("tiny"),
        nodes,
        tensors: Vec::new(),
        inputs: inputs.iter().map(|word| signal(word)).collect(),
        outputs: outputs.iter().map(|word| signal(word)).collect(),
    }
}

fn relu() -> NetworkModel {
    model(graph(vec![node("Relu", &["x"], &["y"])], &["x"], &["y"]))
}

fn weights(location: &str, offset: u64, length: u64) -> Tensor {
    Tensor {
        name: name("w"),
        element: Element::Float,
        dims: vec![2, 3],
        contents: Contents::External(External { location: name(location), offset, length }),
    }
}

fn graph_bytes(written: &[u8]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    inner(written, 7)
}

fn hex(bytes: &[u8]) -> String {
    let mut shown = String::new();
    for byte in bytes {
        write!(shown, "{byte:02x}").unwrap_or_default();
    }
    shown.push('\n');
    shown
}

fn accepted(model: &NetworkModel) -> Result<bool, Flaw> {
    model.encoded().map(|bytes| !bytes.is_empty())
}

fn flaw(model: &NetworkModel) -> Result<Flaw, Box<dyn std::error::Error>> {
    match model.encoded() {
        Err(found) => Ok(found),
        Ok(_) => Err("the graph was accepted".into()),
    }
}

#[test]
fn a_graph_of_one_node_is_written_as_the_bytes_on_record() -> Tested {
    let written = relu().encoded()?;
    assert_golden(Path::new(CRATE), "onnx-relu.txt", &hex(&written));
    Ok(())
}

#[test]
fn a_model_holds_its_version_its_graph_and_its_operator_set() -> Tested {
    let written = relu().encoded()?;
    assert_eq!(unsigned(&written, 1)?, IR_VERSION);
    let opsets = messages(&written, 8)?;
    assert_eq!(opsets.len(), 1);
    let opset = opsets.first().ok_or("no operator set")?;
    assert_eq!(text(opset, 1)?, "");
    assert_eq!(unsigned(opset, 2)?, OPSET);
    let held = graph_bytes(&written)?;
    assert_eq!(text(&held, 2)?, "tiny");
    Ok(())
}

#[test]
fn a_node_holds_its_inputs_outputs_name_and_operator() -> Tested {
    let written = relu().encoded()?;
    let nodes = messages(&graph_bytes(&written)?, 1)?;
    let held = nodes.first().ok_or("no node")?;
    assert_eq!(text(held, 1)?, "x");
    assert_eq!(text(held, 2)?, "y");
    assert_eq!(text(held, 3)?, "Relu-y");
    assert_eq!(text(held, 4)?, "Relu");
    Ok(())
}

#[test]
fn a_value_info_holds_its_element_and_a_shape_of_numbers_and_names() -> Tested {
    let written = relu().encoded()?;
    let inputs = messages(&graph_bytes(&written)?, 11)?;
    let held = inputs.first().ok_or("no input")?;
    assert_eq!(text(held, 1)?, "x");
    let tensor = inner(&inner(held, 2)?, 1)?;
    assert_eq!(unsigned(&tensor, 1)?, FLOAT);
    let dimensions = messages(&inner(&tensor, 2)?, 1)?;
    assert_eq!(dimensions.len(), 2);
    assert_eq!(text(dimensions.first().ok_or("no dimension")?, 2)?, "batch");
    assert_eq!(unsigned(dimensions.get(1).ok_or("no second dimension")?, 1)?, 4);
    Ok(())
}

#[test]
fn attributes_of_every_kind_are_written_with_their_type() -> Tested {
    let mut gemm = node("Gemm", &["x"], &["y"]);
    gemm.attributes = vec![
        Attribute { name: name("alpha"), setting: Setting::Float(0.5) },
        Attribute { name: name("axis"), setting: Setting::Int(-1) },
        Attribute { name: name("axes"), setting: Setting::Ints(vec![0, 2, -3]) },
        Attribute { name: name("mode"), setting: Setting::Text(name("nearest")) },
    ];
    let written = model(graph(vec![gemm], &["x"], &["y"])).encoded()?;
    let nodes = messages(&graph_bytes(&written)?, 1)?;
    let attributes = messages(nodes.first().ok_or("no node")?, 5)?;
    assert_eq!(attributes.len(), 4);
    let [scale, axis, listed, mode] = attributes.as_slice() else { return Err("four attributes expected".into()) };
    assert_eq!(text(scale, 1)?, "alpha");
    assert_eq!(sole(scale, 2)?, Content::Fixed32(0.5_f32.to_bits()));
    assert_eq!(unsigned(scale, 20)?, 1);
    assert_eq!(unsigned(axis, 3)?, u64::MAX);
    assert_eq!(unsigned(axis, 20)?, 2);
    assert_eq!(numbered(listed, 8)?, [Content::Varint(0), Content::Varint(2), Content::Varint(u64::MAX - 2)]);
    assert_eq!(unsigned(listed, 20)?, 7);
    assert_eq!(inner(mode, 4)?, b"nearest");
    assert_eq!(unsigned(mode, 20)?, 3);
    Ok(())
}

#[test]
fn a_tensor_with_external_data_round_trips_its_place_in_the_file() -> Tested {
    let mut held = graph(vec![node("Relu", &["w"], &["y"])], &[], &["y"]);
    held.tensors = vec![weights("weights.bin", 4096, 24)];
    let written = model(held).encoded()?;
    let tensors = messages(&graph_bytes(&written)?, 5)?;
    let tensor = tensors.first().ok_or("no tensor")?;
    assert_eq!(text(tensor, 8)?, "w");
    assert_eq!(unsigned(tensor, 2)?, FLOAT);
    assert_eq!(unsigned(tensor, 14)?, EXTERNAL);
    assert_eq!(numbered(tensor, 1)?, [Content::Varint(2), Content::Varint(3)]);
    assert_eq!(numbered(tensor, 9)?, []);
    let entries = messages(tensor, 13)?;
    let pairs: Vec<Vec<String>> = entries
        .iter()
        .map(|entry| Ok(vec![text(entry, 1)?, text(entry, 2)?]))
        .collect::<Result<_, Box<dyn std::error::Error>>>()?;
    assert_eq!(pairs, [vec!["location", "weights.bin"], vec!["offset", "4096"], vec!["length", "24"]]);
    Ok(())
}

#[test]
fn a_tensor_with_its_values_inside_holds_them_as_raw_data() -> Tested {
    let mut held = graph(vec![node("Relu", &["w"], &["y"])], &[], &["y"]);
    held.tensors = vec![Tensor {
        name: name("w"),
        element: Element::Int64,
        dims: vec![1],
        contents: Contents::Raw(vec![5, 0, 0, 0, 0, 0, 0, 0]),
    }];
    let written = model(held).encoded()?;
    let tensors = messages(&graph_bytes(&written)?, 5)?;
    let tensor = tensors.first().ok_or("no tensor")?;
    assert_eq!(unsigned(tensor, 2)?, INT64);
    assert_eq!(inner(tensor, 9)?, [5, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(numbered(tensor, 14)?, []);
    assert_eq!(numbered(tensor, 13)?, []);
    Ok(())
}

#[test]
fn every_element_kind_has_its_own_code() -> Tested {
    let kinds =
        [(Element::Float, 1), (Element::Int8, 3), (Element::Int32, 6), (Element::Int64, 7), (Element::Float16, 10)];
    for (element, code) in kinds {
        let mut held = graph(vec![node("Relu", &["x"], &["y"])], &["x"], &["y"]);
        held.inputs = vec![ValueInfo { name: name("x"), element, shape: Vec::new() }];
        let written = model(held).encoded()?;
        let inputs = messages(&graph_bytes(&written)?, 11)?;
        let tensor = inner(&inner(inputs.first().ok_or("no input")?, 2)?, 1)?;
        assert_eq!(unsigned(&tensor, 1)?, code);
        assert_eq!(numbered(&tensor, 2)?, [Content::Bytes(Vec::new())]);
    }
    Ok(())
}

#[test]
fn a_node_may_read_a_tensor_an_input_or_an_earlier_node() {
    let mut held = graph(vec![node("Add", &["x", "w"], &["a"]), node("Relu", &["a"], &["y"])], &["x"], &["y"]);
    held.tensors = vec![weights("weights.bin", 0, 24)];
    assert_eq!(accepted(&model(held)), Ok(true));
}

#[test]
fn a_node_may_leave_an_optional_input_empty() {
    let held = graph(vec![node("Clip", &["x", ""], &["y"])], &["x"], &["y"]);
    assert_eq!(accepted(&model(held)), Ok(true));
}

#[test]
fn a_node_that_names_a_missing_input_is_refused_with_the_name() -> Tested {
    let held = graph(vec![node("Add", &["x", "ghost"], &["y"])], &["x"], &["y"]);
    assert_eq!(flaw(&model(held))?, Flaw::Missing { node: name("Add-y"), input: name("ghost") });
    Ok(())
}

#[test]
fn a_node_that_reads_the_output_of_a_later_node_is_refused() -> Tested {
    let held = graph(vec![node("Relu", &["a"], &["y"]), node("Relu", &["x"], &["a"])], &["x"], &["y"]);
    assert_eq!(flaw(&model(held))?, Flaw::Missing { node: name("Relu-y"), input: name("a") });
    Ok(())
}

#[test]
fn a_name_given_twice_is_refused_wherever_it_repeats() -> Tested {
    let second = Node { name: name("second"), ..node("Relu", &["x"], &["y"]) };
    let twice_output = graph(vec![node("Relu", &["x"], &["y"]), second], &["x"], &["y"]);
    assert_eq!(flaw(&model(twice_output))?, Flaw::Repeated(name("y")));
    let twice_input = graph(vec![node("Relu", &["x"], &["y"])], &["x", "x"], &["y"]);
    assert_eq!(flaw(&model(twice_input))?, Flaw::Repeated(name("x")));
    let mut tensor_and_input = graph(vec![node("Relu", &["x"], &["y"])], &["x"], &["y"]);
    tensor_and_input.tensors = vec![Tensor { name: name("x"), ..weights("weights.bin", 0, 24) }];
    assert_eq!(flaw(&model(tensor_and_input))?, Flaw::Repeated(name("x")));
    let mut twice_node = graph(vec![node("Relu", &["x"], &["a"]), node("Relu", &["a"], &["y"])], &["x"], &["y"]);
    twice_node.nodes = twice_node.nodes.into_iter().map(|held| Node { name: name("same"), ..held }).collect();
    assert_eq!(flaw(&model(twice_node))?, Flaw::Repeated(name("same")));
    Ok(())
}

#[test]
fn nodes_without_a_name_do_not_repeat_each_other() {
    let mut held = graph(vec![node("Relu", &["x"], &["a"]), node("Relu", &["a"], &["y"])], &["x"], &["y"]);
    held.nodes = held.nodes.into_iter().map(|each| Node { name: String::new(), ..each }).collect();
    assert_eq!(accepted(&model(held)), Ok(true));
}

#[test]
fn a_graph_output_that_nothing_provides_is_refused_with_the_name() -> Tested {
    let held = graph(vec![node("Relu", &["x"], &["y"])], &["x"], &["z"]);
    assert_eq!(flaw(&model(held))?, Flaw::Unmade(name("z")));
    Ok(())
}

#[test]
fn a_refusal_says_the_name_and_what_to_do() {
    let missing = Flaw::Missing { node: name("Add"), input: name("ghost") }.to_string();
    assert_eq!(
        missing,
        "the node `Add` reads `ghost`, which no graph input, tensor or earlier node provides: name an input, a \
         tensor or a node before it"
    );
    assert_eq!(
        Flaw::Repeated(name("y")).to_string(),
        "the graph names `y` twice: give every input, tensor, node and output its own name"
    );
    assert_eq!(
        Flaw::Unmade(name("z")).to_string(),
        "the graph's output `z` is provided by no input, tensor or node: name one that is"
    );
}

#[test]
fn a_model_holds_exactly_three_fields() -> Tested {
    assert_eq!(fields(&relu().encoded()?)?.len(), 3);
    Ok(())
}
