use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::rig::{WIDTH, model};

const ROUNDS: u32 = 200;
const HOSTILE: [u32; 3] = [100_000, 0x8000_0000, u32::MAX];

fn hostile_row(seeded: &mut Seeded, known: u32, most: u32) -> Result<Vec<u32>, std::num::TryFromIntError> {
    let length = match seeded.below(12) {
        0 => 0,
        1 => u64::from(most),
        2 => u64::from(most).saturating_add(1),
        _ => seeded.below(9).saturating_add(1),
    };
    let mut row = (0..length)
        .map(|_| u32::try_from(seeded.below(u64::from(known))))
        .collect::<Result<Vec<u32>, std::num::TryFromIntError>>()?;
    let odd = HOSTILE.into_iter().chain([known]).nth(usize::try_from(seeded.below(40))?);
    row.extend(odd.filter(|_| length > 0 && length < u64::from(most)));
    Ok(row)
}

#[test]
fn hostile_token_batches_are_refused() -> Tested {
    let (_folder, package, mut loaded) = model(TinyModel::Qwen3)?;
    let (known, most) = (package.formula().vocabulary, package.formula().most_tokens);
    let mut seeded = Seeded::new(17);
    let mut met = [0_u32; 4];
    for _ in 0..ROUNDS {
        let count = seeded.below(5);
        let rows = (0..count).map(|_| hostile_row(&mut seeded, known, most)).collect::<Result<Vec<_>, _>>()?;
        let empty = rows.iter().any(Vec::is_empty);
        let long = rows.iter().find(|row| row.len() > usize::try_from(most).unwrap_or(usize::MAX));
        let unknown = rows.iter().flatten().find(|id| **id >= known);
        let (kind, wanted) = if empty {
            (0, Some("a row holds no token: every row needs at least one".to_owned()))
        } else if let Some(row) = long {
            let said =
                format!("a row holds {} tokens, more than the recipe's {most}: cut it to most_tokens", row.len());
            (1, Some(said))
        } else if let Some(id) = unknown {
            let said = format!("a row holds the token {id}, but the model knows only {known}: use its own tokenizer");
            (2, Some(said))
        } else {
            (3, None)
        };
        *met.get_mut(kind).ok_or("a kind")? += 1;
        match loaded.embed(&rows) {
            Ok(vectors) => assert_eq!((vectors.len(), None), (rows.len().saturating_mul(WIDTH), wanted)),
            Err(error) => assert_eq!(Some(error.to_string()), wanted),
        }
    }
    assert!(met.iter().all(|met| *met > 10), "{met:?}");
    Ok(())
}
