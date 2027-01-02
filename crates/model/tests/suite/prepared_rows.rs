use sift_model::formula::Purpose;
use sift_model::prepared_rows::{FullCalls, PreparedRows};
use sift_model::rung::Rung;
use sift_proto::lengths::RowLengths;

const WEIGHTS: u64 = 693_000_000;

const fn rows(rows: u32, tokens: u32) -> Rung {
    Rung { rows, tokens }
}

#[test]
fn an_embedding_model_runs_bulk_calls_of_four_thousand_tokens_and_the_phrasings_of_a_search_together() {
    let lengths = RowLengths { most: 4_096, step: 16, parts: 32 };
    let wanted = PreparedRows {
        bulk: Some(FullCalls { lengths, steps: [64; 4], area: 4_096, sessions: 1 }),
        searches: FullCalls {
            lengths: RowLengths { parts: 8, ..lengths },
            steps: [1, 5, 20, 20],
            area: 2_560,
            sessions: 1,
        },
    };
    assert_eq!(PreparedRows::of(Purpose::Embedding, rows(64, 4_096)), wanted);
}

#[test]
fn a_ranking_model_runs_twenty_rows_a_call_or_a_part_of_them_in_two_sessions_side_by_side() {
    let lengths = RowLengths { most: 512, step: 128, parts: 32 };
    let wanted =
        PreparedRows { bulk: None, searches: FullCalls { lengths, steps: [5, 10, 15, 20], area: 10_240, sessions: 2 } };
    assert_eq!(PreparedRows::of(Purpose::Ranking, rows(100, 512)), wanted);
}

#[test]
fn a_prepared_model_needs_its_weights_once_a_session_and_the_memory_of_its_full_calls() {
    let needs = |purpose, largest| PreparedRows::of(purpose, largest).needs(purpose, WEIGHTS);
    let (embedding, ranking) = (needs(Purpose::Embedding, rows(64, 4_096)), needs(Purpose::Ranking, rows(100, 512)));
    assert_eq!(embedding, (1 << 29) + 2 * (WEIGHTS + 4_096 * 29_000));
    assert_eq!(ranking, (1 << 29) + 2 * (WEIGHTS + 10_240 * 12_600));
    assert!(embedding < 8_000_000_000 * 9 / 10, "a card of 8 GB is refused the model: {embedding}");
}
