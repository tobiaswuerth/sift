use sift_infer::loaded::Loaded;
use sift_model::libraries::ModelRoute;
use sift_model::package::Device as PackageDevice;
use sift_testkit::clock::Still;

use crate::Tested;
use crate::graph;
use crate::session::{Sample, embedding_reference, placed, recipe, reference, refusal, runtime, sample_rows};

#[test]
fn a_model_that_answers_its_timing_rows_wrongly_is_not_timed() -> Tested {
    let reference = embedding_reference(&[vec![1], vec![2]])?;
    let fixture = placed(&graph::stretched()?, &recipe("embedding", graph::WIDTH, "stretched", 0.99), &reference)?;
    let loaded = Loaded::load(&fixture.package, runtime()?, ModelRoute::Cpu)?;
    let said = loaded.measure(&Still::default()).err().map(|breakdown| breakdown.to_string());
    assert_eq!(said.as_deref(), Some("the graph answered a vector that is not of length one"));
    std::fs::remove_file(fixture.package.files(PackageDevice::Cpu).graph)?;
    let gone = loaded.measure(&Still::default()).err().map(|breakdown| breakdown.to_string());
    assert!(gone.as_deref().is_some_and(|gone| gone.starts_with("the runtime failed: ")), "{gone:?}");
    Ok(())
}

#[test]
fn a_row_without_a_vector_is_held_against_the_shortest_row_of_the_packages_reference() -> Tested {
    let reference = embedding_reference(&[vec![2, 3], vec![4, 5, 6]])?;
    let fixture = placed(&graph::silent()?, &recipe("embedding", graph::WIDTH, "silent", 0.99), &reference)?;
    let loaded = Loaded::load(&fixture.package, runtime()?, ModelRoute::Cpu)?;
    for word in [0, 1] {
        let values = loaded.embed(&[vec![word]])?;
        assert_eq!(values.len(), graph::WIDTH);
        assert!(values.iter().all(|value| value.is_nan()), "{word}: {values:?}");
    }
    Ok(())
}

#[test]
fn a_graph_that_answers_no_value_a_row_is_refused() -> Tested {
    let reference = embedding_reference(&sample_rows())?;
    let fixture = placed(&graph::void()?, &recipe("embedding", graph::WIDTH, "void", 0.99), &reference)?;
    let said = refusal(runtime()?.session(&fixture.package, ModelRoute::Cpu))?;
    assert!(said.starts_with("the graph answered a shape sift cannot read: [") && said.ends_with(", 0]"), "{said}");
    Ok(())
}

#[test]
fn a_reference_vector_of_another_length_is_compared_by_its_direction_alone() -> Tested {
    let mut samples = Vec::new();
    for row in sample_rows() {
        let output = graph::expected(&row)?.iter().map(|value| value * 0.5).collect();
        samples.push(Sample { row, output });
    }
    let reference = reference(u32::try_from(graph::WIDTH)?, samples)?;
    let fixture = placed(&graph::pooled()?, &recipe("embedding", graph::WIDTH, "vectors", 0.99), &reference)?;
    assert_eq!(runtime()?.session(&fixture.package, ModelRoute::Cpu)?.route(), ModelRoute::Cpu);
    Ok(())
}
