use sift_infer::batching::ReaderBatching;
use sift_infer::rounding::Shapes;
use sift_infer::session::decoding::ReaderFiles;
use sift_model::onnx::{
    Attribute, Contents, Dimension, Element, Graph, NetworkModel, Node, Opset, Setting, Tensor, ValueInfo,
};
use sift_testkit::tiny_reader::READER_LAYERS;

use crate::Tested;
use crate::reading_decoder::{bench, processor_files};
use crate::reading_regions::reader_on;

const GRAPH_VERSION: u64 = 8;
const OPERATORS: u64 = 17;
const FEW_STEPS: usize = 2;
const SLIGHTLY_DIM: f32 = 0.98;
const REFUSED_AT_THE_REFILL: &str = "the reference check failed at place 3 of what the reader writes";
const REFUSED_BESIDE: &str = "the reference check failed at place 1 of what the reader writes";

fn node(operator: &str, inputs: &[&str], output: &str) -> Node {
    Node {
        name: output.to_owned(),
        operator: operator.to_owned(),
        inputs: inputs.iter().map(|input| (*input).to_owned()).collect(),
        outputs: vec![output.to_owned()],
        attributes: Vec::new(),
        domain: String::new(),
    }
}

fn joined(inputs: &[&str], output: &str) -> Node {
    let along = Attribute { name: "axis".to_owned(), setting: Setting::Int(0) };
    Node { attributes: vec![along], ..node("Concat", inputs, output) }
}

fn zeros(name: &str, count: u8) -> Tensor {
    let bytes = vec![0_u8; usize::from(count).saturating_mul(8)];
    let dims = vec![u64::from(count)];
    Tensor { name: name.to_owned(), element: Element::Int64, dims, contents: Contents::Raw(bytes) }
}

fn sized(name: &str, element: Element, sides: &[&str]) -> ValueInfo {
    let shape = sides.iter().map(|side| Dimension::Named((*side).to_owned())).collect();
    ValueInfo { name: name.to_owned(), element, shape }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum SeatFlaw {
    ForgetsTheOthers,
    DimsWhoSitsBeside(f32),
}

fn real(name: &str, value: f32) -> Tensor {
    let contents = Contents::Raw(value.to_le_bytes().to_vec());
    Tensor { name: name.to_owned(), element: Element::Float, dims: vec![1], contents }
}

fn numbers(name: &str, values: &[i64]) -> Tensor {
    let bytes = values.iter().flat_map(|value| value.to_le_bytes()).collect();
    let dims = vec![u64::try_from(values.len()).unwrap_or(0)];
    Tensor { name: name.to_owned(), element: Element::Int64, dims, contents: Contents::Raw(bytes) }
}

pub(crate) fn flawed_seat(flaw: SeatFlaw) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let to_real = Attribute { name: "to".to_owned(), setting: Setting::Int(1) };
    let mut nodes = vec![
        node("Shape", &["padding_fresh"], "padding"),
        joined(&["zeros3", "padding", "zeros4"], "pads_k"),
        joined(&["zeros2", "padding", "zeros1", "zeros4"], "pads_v"),
        node("Equal", &["seats_taken", "zeros1"], "first_seat"),
        Node { attributes: vec![to_real], ..node("Cast", &["first_seat"], "kept_share") },
        node("Unsqueeze", &["kept_share", "last_axes"], "first"),
        node("Mul", &["first", "undimmed"], "lifted"),
        node("Add", &["lifted", "dim"], "kept"),
    ];
    let counts =
        [sized("padding_fresh", Element::Int64, &["padding"]), sized("seats_taken", Element::Int64, &["fresh", "one"])];
    let (mut inputs, mut outputs) = (counts.to_vec(), Vec::new());
    for layer in 0..READER_LAYERS {
        for part in ["k", "v"] {
            let (old, fresh) = (format!("o{part}{layer}"), format!("f{part}{layer}"));
            let (blank, wide, seated) = (format!("{old}_blank"), format!("{fresh}_wide"), format!("{old}_out"));
            let spoiled = format!("{fresh}_spoiled");
            nodes.push(node("Sub", &[&old, &old], &blank));
            nodes.push(node("Mul", &[&fresh, "kept"], &spoiled));
            let [others, own] = match flaw {
                SeatFlaw::ForgetsTheOthers => [&blank, &fresh],
                SeatFlaw::DimsWhoSitsBeside(_) => [&old, &spoiled],
            };
            nodes.push(node("Pad", &[own, &format!("pads_{part}")], &wide));
            nodes.push(node("ScatterND", &[others, "seats_taken", &wide], &seated));
            inputs.push(sized(&old, Element::Float, &["rows", "a", "b", "c"]));
            inputs.push(sized(&fresh, Element::Float, &["fresh", "a", "d", "e"]));
            outputs.push(sized(&seated, Element::Float, &["rows", "a", "b", "c"]));
        }
    }
    let mut tensors = vec![zeros("zeros1", 1), zeros("zeros2", 2), zeros("zeros3", 3), zeros("zeros4", 4)];
    let dim = match flaw {
        SeatFlaw::ForgetsTheOthers => 1.0,
        SeatFlaw::DimsWhoSitsBeside(dim) => dim,
    };
    tensors.extend([numbers("last_axes", &[2, 3]), real("dim", dim), real("undimmed", 1.0 - dim)]);
    let graph = Graph { name: "flawed_seat".to_owned(), nodes, tensors, inputs, outputs };
    let opsets = vec![Opset { domain: String::new(), version: OPERATORS }];
    Ok(NetworkModel { ir_version: GRAPH_VERSION, opsets, graph }.encoded()?)
}

#[test]
fn a_reader_whose_seat_damages_rows_is_refused_by_the_reference_check_whichever_rows_they_are() -> Tested {
    let bench = bench()?;
    let reference = bench.package.reference().clone();
    let sound = processor_files(&bench.single);
    let kept = reader_on(&sound, ReaderBatching::whole(FEW_STEPS))?.checked(&reference);
    assert_eq!(kept.err().map(|fault| fault.to_string()), None);
    let folder = tempfile::tempdir()?;
    let seat = folder.path().join("seat.onnx");
    for (flaw, said) in
        [(SeatFlaw::ForgetsTheOthers, REFUSED_AT_THE_REFILL), (SeatFlaw::DimsWhoSitsBeside(0.0), REFUSED_BESIDE)]
    {
        std::fs::write(&seat, flawed_seat(flaw)?)?;
        let flawed = ReaderFiles { seat: &seat, ..sound };
        let refused = reader_on(&flawed, ReaderBatching::whole(FEW_STEPS))?.checked(&reference);
        assert_eq!(refused.err().map(|fault| fault.to_string()).as_deref(), Some(said));
    }
    Ok(())
}

#[test]
fn the_reference_a_reader_gives_back_is_the_reading_that_sat_first() -> Tested {
    let bench = bench()?;
    let reference = bench.package.reference().clone();
    let sound = processor_files(&bench.single);
    let first = reader_on(&sound, ReaderBatching::whole(FEW_STEPS))?.reread(&reference)?;
    let folder = tempfile::tempdir()?;
    let seat = folder.path().join("seat.onnx");
    std::fs::write(&seat, flawed_seat(SeatFlaw::DimsWhoSitsBeside(SLIGHTLY_DIM))?)?;
    let dimmed = ReaderFiles { seat: &seat, ..sound };
    let read = reader_on(&dimmed, ReaderBatching::whole(FEW_STEPS))?.reread(&reference)?;
    assert_eq!(read, first);
    assert_eq!(first.words.len(), 16);
    Ok(())
}

const PARTED: ReaderBatching =
    ReaderBatching { rows: 5, sight_rows: 3, prompt_rows: 4, room: FEW_STEPS, hands: 1, shapes: Shapes::Laddered };

fn blanking_stack(blanked: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let (mut nodes, mut inputs, mut outputs) = (Vec::new(), Vec::new(), Vec::new());
    for layer in 0..READER_LAYERS {
        for part in ["k", "v"] {
            let named = |block: &str| format!("{block}{part}{layer}");
            let (own, blank, stacked) = (named(blanked), named("blank_"), named("o") + "_out");
            nodes.push(node("Sub", &[&own, &own], &blank));
            let taken = ["o", "f"].map(|block| if block == blanked { blank.clone() } else { named(block) });
            nodes.push(joined(&[&taken[0], &taken[1]], &stacked));
            inputs.extend(["o", "f"].map(|block| sized(&named(block), Element::Float, &[block, "a", "b", "c"])));
            outputs.push(sized(&stacked, Element::Float, &["rows", "a", "b", "c"]));
        }
    }
    let graph = Graph { name: "blanking_stack".to_owned(), nodes, tensors: Vec::new(), inputs, outputs };
    let opsets = vec![Opset { domain: String::new(), version: OPERATORS }];
    Ok(NetworkModel { ir_version: GRAPH_VERSION, opsets, graph }.encoded()?)
}

#[test]
fn a_reader_that_stacks_its_prompts_wrongly_is_refused_by_the_reference_check() -> Tested {
    let bench = bench()?;
    let (reference, sound) = (bench.package.reference(), processor_files(&bench.single));
    let said = |files: &ReaderFiles<'_>, batching| -> Result<Option<String>, Box<dyn std::error::Error>> {
        Ok(reader_on(files, batching)?.checked(reference).err().map(|fault| fault.to_string()))
    };
    assert_eq!(said(&sound, PARTED)?, None);
    let folder = tempfile::tempdir()?;
    let stack = folder.path().join("stack.onnx");
    for blanked in ["o", "f"] {
        std::fs::write(&stack, blanking_stack(blanked)?)?;
        let flawed = ReaderFiles { stack: &stack, ..sound };
        assert_eq!(said(&flawed, PARTED)?.as_deref(), Some(REFUSED_BESIDE), "{blanked}");
        assert_eq!(said(&flawed, ReaderBatching { shapes: Shapes::Exact, ..PARTED })?, None, "{blanked}");
    }
    Ok(())
}

#[test]
fn the_fewest_prompts_that_are_made_in_parts_are_known_where_a_seat_is_left_beside_them() {
    let parted = |shapes, rows, prompt_rows| ReaderBatching { shapes, rows, prompt_rows, ..PARTED }.parted();
    let (on, off) = (Shapes::Laddered, Shapes::Exact);
    assert_eq!(
        [parted(on, 16, 8), parted(on, 4, 4), parted(on, 3, 4), parted(on, 2, 2)],
        [Some(3), Some(3), None, None]
    );
    assert_eq!([parted(off, 16, 8), parted(off, 9, 8), parted(off, 2, 2)], [Some(9), None, None]);
    assert_eq!(ReaderBatching::whole(FEW_STEPS).parted(), None);
}
