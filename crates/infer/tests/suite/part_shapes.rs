use std::fmt::Write as _;
use std::path::Path;

use sift_infer::part_shapes::{ReaderGraphs, range_of, sheet_range, strip_range};
use sift_infer::reader_engines::{ENGINE_PARTS, ReaderBoxes};
use sift_infer::session::provider::ShapeRange;
use sift_model::describing_recipe::DescribingRecipe;
use sift_model::onnx::{Dimension, Element, ValueInfo};
use sift_model::reading_recipe::ReadingRecipe;
use sift_testkit::golden::assert_golden;

use crate::Tested;
use crate::describing_model::describer_bench;
use crate::reading_decoder::bench;

fn told(written: &mut String, name: &str, range: &ShapeRange) -> std::fmt::Result {
    let ShapeRange { least, usual, most } = range;
    writeln!(written, "{name}\n  least {least}\n  usual {usual}\n  most  {most}")
}

fn parts_told(written: &mut String, name: &str, graphs: &ReaderGraphs, boxes: ReaderBoxes) -> Tested {
    for part in ENGINE_PARTS {
        told(written, &format!("{name} {}", part.folder()), &graphs.range(part, boxes)?)?;
    }
    Ok(())
}

#[test]
fn a_side_of_a_graph_that_has_no_size_is_a_fault_and_not_taken_for_another() -> Tested {
    let (reading, describing) = (bench()?, describer_bench()?);
    let input = |side: &str| ValueInfo {
        name: "picture".to_owned(),
        element: Element::Float,
        shape: vec![Dimension::Named(side.to_owned()), Dimension::Fixed(3)],
    };
    let all = [
        ReaderBoxes::of(reading.package.recipe(), 8).laddered(),
        ReaderBoxes::describing(describing.package.recipe(), 2).laddered(),
    ];
    for (boxes, part) in all.into_iter().flat_map(|boxes| ENGINE_PARTS.map(|part| (boxes, part))) {
        let said = range_of(&[input("rows"), input("strange")], part, boxes).err().map(|fault| fault.to_string());
        let why = "the graph answered a shape sift cannot read: the side `strange` of the input `picture` has no size";
        assert_eq!(said.as_deref(), Some(why), "{part:?}");
        let known = range_of(&[input("recent")], part, boxes)?;
        assert_eq!(known.most, format!("picture:{}x3", boxes.room), "{part:?}");
    }
    Ok(())
}

#[test]
fn the_shapes_told_to_the_builder_and_to_the_provider_are_those_of_the_golden_file() -> Tested {
    let (reading, describing) = (bench()?, describer_bench()?);
    let reading = ReadingRecipe {
        most_words: 4096,
        hidden: 1024,
        head_dim: 128,
        patch: 14,
        merge: 2,
        most_pixels: 1_003_520,
        ..reading.package.recipe().clone()
    };
    let describing = DescribingRecipe {
        most_words: 2048,
        hidden: 1024,
        kv_heads: 8,
        head_dim: 128,
        patch: 14,
        merge: 2,
        longest: 1540,
        ..describing.package.recipe().clone()
    };
    let mut written = String::new();
    let models = [
        ("reading", ReaderGraphs::reading(&reading), ReaderBoxes::of(&reading, 8)),
        ("describing", ReaderGraphs::describing(&describing), ReaderBoxes::describing(&describing, 2)),
    ];
    for (name, graphs, boxes) in &models {
        parts_told(&mut written, &format!("engine {name}"), graphs, *boxes)?;
        parts_told(&mut written, &format!("provider {name}"), graphs, boxes.laddered())?;
    }
    told(&mut written, "lines detector", &sheet_range())?;
    told(&mut written, "lines recogniser", &strip_range())?;
    assert_golden(Path::new(env!("CARGO_MANIFEST_DIR")), "part-shapes.txt", &written);
    Ok(())
}
