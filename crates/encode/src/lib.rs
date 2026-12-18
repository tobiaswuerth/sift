mod answers;
pub mod worker;

use sift_proto::message::Model;

pub trait Encoder: Send + Sync {
    fn model(&self) -> &Model;

    fn tokens(&self, text: &str, query: bool) -> Result<Vec<u32>, String>;

    fn encode(&self, rows: Vec<Vec<u32>>, urgent: bool) -> Result<Vec<Vec<f32>>, String>;

    /// Why the encoder answers no more calls, once it cannot: a worker whose link broke. It is then started anew.
    fn broken(&self) -> Option<String> {
        None
    }
}

pub fn vectors(encoder: &dyn Encoder, rows: Vec<Vec<u32>>, urgent: bool) -> Result<Vec<Vec<f32>>, String> {
    let (asked, width) = (rows.len(), usize::try_from(encoder.model().width).unwrap_or(usize::MAX));
    let vectors = encoder.encode(rows, urgent)?;
    let whole = |vector: &Vec<f32>| vector.len() == width && vector.iter().all(|value| value.is_finite());
    if vectors.len() == asked && vectors.iter().all(whole) {
        Ok(vectors)
    } else {
        Err("the model answered with vectors that are missing, of another width or not numbers: check the model \
             folder, then sync again"
            .to_owned())
    }
}
