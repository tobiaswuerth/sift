use std::error::Error;

use sift_infer::loaded::Loaded;
use sift_model::libraries::ModelRoute;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::rig::{EMBEDDERS, Packed, apart, packed, packed_by_name, row};

const NEAR: f32 = 2e-3;

fn halved(cache: &Packed) -> Result<Loaded, Box<dyn Error>> {
    let folder = cache.output.path().join(cache.package.name().to_string());
    let recipe = folder.join("package.json");
    let text = std::fs::read_to_string(&recipe)?;
    let exchanged = text.replace("graphs.cpu/", "graphs.wide/").replace("graphs.gpu/", "graphs.cpu/");
    std::fs::write(&recipe, exchanged.replace("graphs.wide/", "graphs.gpu/"))?;
    let package = packed_by_name(&folder)?;
    Ok(Loaded::load(&package, cache.runtime, ModelRoute::Cpu)?)
}

fn long_and_short(most: u32) -> Result<Vec<Vec<u32>>, Box<dyn Error>> {
    let mut seeded = Seeded::new(21);
    let words = u64::from(most).saturating_sub(2);
    Ok(vec![row(&mut seeded, words)?, row(&mut seeded, 1)?])
}

#[test]
fn the_sixteen_bit_graph_of_every_embedding_model_gives_the_vectors_of_the_wide_one() -> Tested {
    for kind in EMBEDDERS {
        let cache = packed(kind)?;
        let rows = long_and_short(cache.package.formula().most_tokens)?;
        let wide = cache.loaded.embed(&rows)?;
        let half = halved(&cache)?.embed(&rows)?;
        assert_eq!(half.len(), wide.len(), "{kind:?}");
        let gap = apart(&half, &wide);
        assert!(gap < NEAR, "{kind:?}: differing by {gap}");
    }
    Ok(())
}

#[test]
fn the_sixteen_bit_graph_of_the_ranking_model_gives_the_scores_of_the_wide_one() -> Tested {
    let cache = packed(TinyModel::Ranker)?;
    let rows = long_and_short(cache.package.formula().most_tokens)?;
    let wide = cache.loaded.score(&rows)?;
    let half = halved(&cache)?.score(&rows)?;
    assert_eq!(half.len(), wide.len());
    let gap = apart(&half, &wide);
    assert!(gap < NEAR, "differing by {gap}");
    Ok(())
}
