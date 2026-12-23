use std::error::Error;

use sift_testkit::tiny::TinyModel;

pub(crate) const ROW: [u32; 5] = [1, 3, 4, 5, 2];

pub(crate) const BIASLESS_RANKER: f32 = -0.411_391_32;

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/vectors.txt");

pub(crate) fn expected(kind: TinyModel) -> Result<Vec<f32>, Box<dyn Error>> {
    let text = std::fs::read_to_string(GOLDEN)?;
    let named = format!("{kind:?} Mean ");
    let found = text.lines().find_map(|line| line.strip_prefix(&named));
    let values = found.ok_or_else(|| format!("no golden vector for {kind:?}"))?;
    values.split_whitespace().map(|value| Ok(value.parse::<f32>()?)).collect()
}
