use sift_infer::loaded::Loaded;
use sift_model::libraries::ModelRoute;

use crate::Tested;
use crate::graph;
use crate::session::{Sample, embedding_reference, placed, recipe, reference, refusal, runtime, sample_rows};

#[test]
fn a_row_without_a_vector_is_held_against_the_shortest_row_of_the_packages_reference() -> Tested {
    let reference = embedding_reference(&[vec![2, 3], vec![4, 5, 6]])?;
    let fixture = placed(&graph::silent()?, &recipe("embedding", graph::WIDTH, "silent", 0.99), &reference)?;
    let mut loaded = Loaded::of(runtime()?.processor(&fixture.package)?, &fixture.package);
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
    let said = refusal(runtime()?.processor(&fixture.package))?;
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
    assert_eq!(runtime()?.processor(&fixture.package)?.route(), ModelRoute::Cpu);
    Ok(())
}
