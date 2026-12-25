use std::fmt::Write as _;
use std::path::Path;

use sift_model::context::ContextModel;
use sift_model::onnx::{Dimension, Element, Flaw, ValueInfo};
use sift_testkit::golden::assert_golden;

use crate::reader::{Content, Tested, fields, inner, messages, text, unsigned};

const CRATE: &str = env!("CARGO_MANIFEST_DIR");
const GOLDEN: &str = "context-onnx.txt";
const IR_VERSION: u64 = 10;
const WIDTH: u64 = 1024;

fn signal(name: &str, element: Element) -> ValueInfo {
    ValueInfo {
        name: name.to_owned(),
        element,
        shape: vec![Dimension::Named(String::from("batch")), Dimension::Named(String::from("sequence"))],
    }
}

fn reference() -> ContextModel {
    let inputs = vec![signal("input_ids", Element::Int64), signal("attention_mask", Element::Int64)];
    let output = ValueInfo {
        name: String::from("vectors"),
        element: Element::Float,
        shape: vec![Dimension::Named(String::from("batch")), Dimension::Fixed(WIDTH)],
    };
    ContextModel {
        name: String::from("voyage"),
        inputs,
        outputs: vec![output],
        engine: String::from("voyage-strong+lite.engine"),
        hardware: String::from("89"),
        model: String::from("voyage-mixed.onnx"),
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut shown = String::new();
    for byte in bytes {
        write!(shown, "{byte:02x}").unwrap_or_default();
    }
    shown.push('\n');
    shown
}

#[test]
fn the_context_model_bytes_equal_the_binding_reference_golden() -> Tested {
    let written = reference().encoded()?;
    assert_golden(Path::new(CRATE), GOLDEN, &hex(&written));
    assert_eq!(written.len(), 419);
    Ok(())
}

#[test]
fn a_context_model_whose_signals_share_a_name_is_refused_as_a_graph_is() {
    let mut twice = reference();
    if let Some(output) = twice.outputs.first_mut() {
        output.name = String::from("input_ids");
    }
    assert_eq!(twice.encoded(), Err(Flaw::Repeated(String::from("input_ids"))));
}

#[test]
fn a_context_model_holds_its_versions_graph_node_attributes_and_signals() -> Tested {
    let written = reference().encoded()?;
    assert_eq!(unsigned(&written, 1)?, IR_VERSION);
    check_opsets(&written)?;
    check_graph(&written)?;
    assert_eq!(fields(&written)?.len(), 4);
    assert!(matches!(fields(&written)?.first().map(|field| field.content.clone()), Some(Content::Varint(10))));
    Ok(())
}

fn check_opsets(written: &[u8]) -> Tested {
    let opsets = messages(written, 8)?;
    assert_eq!(opsets.len(), 2);
    let first = opsets.first().ok_or("a default opset")?;
    assert_eq!((text(first, 1)?, unsigned(first, 2)?), (String::new(), 17));
    let second = opsets.get(1).ok_or("a provider opset")?;
    assert_eq!((text(second, 1)?, unsigned(second, 2)?), (String::from("com.microsoft"), 1));
    Ok(())
}

fn check_graph(written: &[u8]) -> Tested {
    let graph = inner(written, 7)?;
    assert_eq!(text(&graph, 2)?, "voyage");
    let nodes = messages(&graph, 1)?;
    let node = nodes.first().ok_or("a node")?;
    assert_eq!(text(node, 4)?, "EPContext");
    assert_eq!(text(node, 7)?, "com.microsoft");
    let attributes = messages(node, 5)?;
    assert_eq!(attributes.len(), 5);
    assert_eq!(text(attributes.first().ok_or("an attribute")?, 1)?, "embed_mode");
    let engine = attributes.get(1).ok_or("the engine attribute")?;
    assert_eq!(inner(engine, 4)?, b"voyage-strong+lite.engine");
    assert_eq!(unsigned(engine, 20)?, 3);
    assert_eq!(messages(&graph, 11)?.len(), 2);
    assert_eq!(messages(&graph, 12)?.len(), 1);
    Ok(())
}

#[test]
fn a_context_model_names_every_output_of_its_engine() -> Tested {
    let mut two = reference();
    let mut second = two.outputs.first().cloned().ok_or("an output")?;
    second.name = String::from("second");
    two.outputs.push(second);
    let written = two.encoded()?;
    let text = String::from_utf8_lossy(&written);
    assert_eq!(text.matches("second").count(), 2);
    assert!(written.len() > reference().encoded()?.len());
    Ok(())
}
