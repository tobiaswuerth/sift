use sift_model::grafted::{Graft, PublishedNetwork};
use sift_model::onnx::{Dimension, Element, Graph, NetworkModel, Node, Opset, ValueInfo};
use sift_model::protobuf::{Emitter, MessageField, fields};
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn node(input: &str, output: &str) -> Node {
    Node {
        name: format!("make_{output}"),
        operator: "Neg".to_owned(),
        inputs: vec![input.to_owned()],
        outputs: vec![output.to_owned()],
        attributes: Vec::new(),
        domain: String::new(),
    }
}

fn value(name: &str, last: Dimension) -> ValueInfo {
    ValueInfo { name: name.to_owned(), element: Element::Float, shape: vec![Dimension::Named("rows".to_owned()), last] }
}

fn network(nodes: Vec<Node>, outputs: Vec<ValueInfo>) -> NetworkModel {
    let graph = Graph {
        name: "drawn".to_owned(),
        nodes,
        tensors: Vec::new(),
        inputs: vec![value("x", Dimension::Fixed(4))],
        outputs,
    };
    NetworkModel { ir_version: 8, opsets: vec![Opset { domain: String::new(), version: 17 }], graph }
}

fn published() -> NetworkModel {
    let nodes = vec![node("x", "a"), node("a", "b"), node("b", "c")];
    let outputs = vec![
        value("a", Dimension::Fixed(4)),
        value("b", Dimension::Named("wide".to_owned())),
        value("c", Dimension::Fixed(300)),
    ];
    network(nodes, outputs)
}

#[test]
fn a_grafted_network_is_the_published_one_with_other_outputs_and_further_nodes() -> Tested {
    let bytes = published().encoded()?;
    let read = PublishedNetwork::read("drawn.onnx", &bytes)?;
    let nodes = [node("c", "d")];
    let outputs = [value("d", Dimension::Fixed(1))];
    let made = read.grafted(&Graft { kept: &["b"], nodes: &nodes, outputs: &outputs })?;
    let mut wanted = published();
    wanted.graph.nodes.extend(nodes);
    wanted.graph.outputs.remove(2);
    wanted.graph.outputs.remove(0);
    wanted.graph.outputs.extend(outputs);
    let sorted = |encoded: &[u8]| -> Option<Vec<Vec<u8>>> {
        let model = fields(encoded)?;
        let graph =
            model.iter().filter(|field| field.is(7)).map(|field| fields(field.body)).collect::<Option<Vec<_>>>()?;
        let mut all: Vec<_> = model.into_iter().filter(|field| !field.is(7)).chain(graph.concat()).collect();
        all.sort_by_key(|field| field.number);
        Some(all.iter().map(|field| field.whole.to_vec()).collect())
    };
    assert_eq!(sorted(&made), sorted(&wanted.encoded()?));
    assert_eq!(sorted(&made).map(|held| held.len()), Some(10));
    Ok(())
}

#[test]
fn the_last_side_of_an_output_is_told_where_it_is_fixed() -> Tested {
    let bytes = published().encoded()?;
    let read = PublishedNetwork::read("drawn.onnx", &bytes)?;
    assert_eq!([read.last_side("a")?, read.last_side("b")?, read.last_side("c")?], [Some(4), None, Some(300)]);
    let lacking = "`drawn.onnx` cannot be used, as it gives no output `e`: use another release of the model";
    let refused = |said: Option<String>| said.is_some_and(|said| said.contains(lacking));
    assert!(refused(read.last_side("e").err().map(|unfit| unfit.to_string())));
    let graft = Graft { kept: &["a", "e"], nodes: &[], outputs: &[] };
    assert!(refused(read.grafted(&graft).err().map(|unfit| unfit.to_string())));
    Ok(())
}

#[test]
fn a_graph_told_in_two_parts_is_read_as_one() -> Tested {
    let bytes = published().encoded()?;
    let whole = fields(&bytes).ok_or("a torn model")?;
    let graph = whole.iter().find(|field| field.is(7)).ok_or("no graph")?;
    let parts = fields(graph.body).ok_or("a torn graph")?;
    let mut torn = Emitter::default();
    for half in [parts.get(..2), parts.get(2..)] {
        let mut part = Emitter::default();
        half.unwrap_or_default().iter().for_each(|field| part.field(field));
        torn.message(7, &part);
    }
    let torn = torn.finish();
    assert_eq!(PublishedNetwork::read("drawn.onnx", &torn)?.last_side("c")?, Some(300));
    Ok(())
}

#[test]
fn every_kind_of_field_is_read_with_its_number_its_body_and_its_whole() {
    let bytes = [0x08, 0xac, 0x02, 0x11, 1, 2, 3, 4, 5, 6, 7, 8, 0x1a, 2, 9, 9, 0x25, 1, 2, 3, 4, 0xa0, 0x01, 5];
    let read = fields(&bytes).unwrap_or_default();
    let told: Vec<_> = read.iter().map(|field| (field.number, field.body, field.whole.len())).collect();
    let eight: &[u8] = &[1, 2, 3, 4, 5, 6, 7, 8];
    assert_eq!(
        told,
        [(1, &[0xac, 0x02][..], 3), (2, eight, 9), (3, &[9, 9][..], 4), (4, &[1, 2, 3, 4][..], 5), (20, &[5][..], 3)]
    );
    let most = [0x08, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01];
    let largest = fields(&most).and_then(|one| one.first().and_then(MessageField::natural));
    assert_eq!(largest, Some(u64::MAX));
    assert_eq!(read.first().and_then(MessageField::natural), Some(300));
    for torn in [&[0x08][..], &[0x80], &[0x0b], &[0x11, 1, 2], &[0x1a, 3, 9, 9], &[0x25, 1], &[0xff; 11]] {
        assert_eq!(fields(torn), None, "{torn:?}");
    }
    let huge = [0x1a, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01];
    assert_eq!((fields(&huge), fields(&[])), (None, Some(Vec::new())));
}

#[test]
fn a_hostile_network_is_read_or_refused_and_what_is_made_of_it_is_whole() -> Tested {
    let bytes = published().encoded()?;
    let mut seeded = Seeded::new(17);
    let (mut made, mut refused) = (0_usize, 0_usize);
    for _ in 0..4000 {
        let mut hostile = bytes.clone();
        for _ in 0..seeded.below(4) {
            let at = usize::try_from(seeded.below(u64::try_from(hostile.len())?))?;
            let byte = u8::try_from(seeded.below(256))?;
            hostile.splice(at..=at, [byte]);
        }
        if seeded.below(3) == 0 {
            hostile.truncate(usize::try_from(seeded.below(u64::try_from(hostile.len())?))?);
        }
        let graft = Graft { kept: &["b"], nodes: &[], outputs: &[] };
        let read = PublishedNetwork::read("drawn.onnx", &hostile);
        match read.and_then(|read| read.last_side("b").and_then(|_| read.grafted(&graft))) {
            Ok(grafted) => {
                assert_eq!(fields(&grafted).map_or(0, |held| held.iter().filter(|field| field.is(7)).count()), 1);
                made += 1;
            }
            Err(unfit) => {
                assert!(unfit.to_string().contains("`drawn.onnx` cannot be used"));
                refused += 1;
            }
        }
    }
    assert_eq!((made, refused), (2161, 1839));
    Ok(())
}
