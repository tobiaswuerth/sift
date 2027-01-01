use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Duration;

use sift_core::num::at;
use sift_encode::Encoder;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::Kit;
use sift_testkit::meaning::{encode, meant};

use crate::blanks::row_of;
use crate::clustering::{Plain, refiled, sheet, synced_whole};
use crate::cutting::{ROWS_A_CALL, clustered_by_row};

type Tested = Result<(), Box<dyn std::error::Error>>;

const SIZE: usize = 100_000;
const HARBOURS: usize = 60;
const RESCUED: usize = 50;

fn harbour(number: usize) -> String {
    format!("harbour h{number}")
}

fn filed(code: &[u8], rank: Option<usize>, blanks: usize, sign: i8) -> Vec<u8> {
    match rank {
        Some(rank) if rank < blanks => vec![0; code.len()],
        Some(_) => code.iter().map(|value| value.cast_signed().wrapping_mul(sign).cast_unsigned()).collect(),
        None => code.to_vec(),
    }
}

#[test]
fn the_50_best_of_the_words_are_scored_exactly_and_a_row_of_zeros_takes_no_place_among_them() -> Tested {
    let kit = Kit::new()?;
    let manner = Manner { most_rows: Some(ROWS_A_CALL), ..Manner::default() };
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("model", manner));
    for number in 0..33 {
        kit.tree.put(&format!("a{number}.md"), &sheet(&format!("a{number}x"), 128));
    }
    for number in 0..HARBOURS {
        kit.tree.put(&format!("h{number}.txt"), &harbour(number));
    }
    synced_whole(&kit)?;
    encode(&kit, &encoder, Duration::from_secs(60))?;
    let by_words: Vec<String> = kit.found("harbour")?;
    assert_eq!(by_words.len(), HARBOURS);
    let row = |at: &str| {
        let path = at.trim_start_matches("kit/").split(':').next();
        row_of(&kit, path.unwrap_or_default())
    };
    let ranks = by_words.iter().map(|at| row(at)).zip(0..).map(|(row, rank)| Ok((row?, rank)));
    let ranks: HashMap<usize, usize> = ranks.collect::<Result<_, Box<dyn std::error::Error>>>()?;
    for blanks in [0, 1, 4, HARBOURS] {
        refiled(&kit, |plain| {
            let written = |sign: i8| {
                let rows = plain.codes.chunks_exact(at(plain.span.width)).enumerate();
                rows.flat_map(|(place, code)| filed(code, ranks.get(&place).copied(), blanks, sign)).collect()
            };
            let (codes, estimated): (Vec<u8>, Vec<u8>) = (written(1), written(-1));
            let Plain { collection, name, span, .. } = plain;
            clustered_by_row(&Plain { collection, name: name.clone(), span: *span, codes }, &estimated)
        })?;
        let answer = meant(&kit, "harbour", SIZE, Some(&encoder))?;
        let best: BTreeSet<&str> = answer.hits.iter().take(RESCUED).map(|hit| hit.at.as_str()).collect();
        let sound: BTreeSet<&str> = by_words.iter().skip(blanks).take(RESCUED).map(String::as_str).collect();
        let missing: Vec<&&str> = sound.difference(&best).collect();
        assert_eq!(missing, Vec::<&&str>::new(), "{blanks} of the words' best have no vector");
        assert_eq!(answer.partial, None);
    }
    Ok(())
}
