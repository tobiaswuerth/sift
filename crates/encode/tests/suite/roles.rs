use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_encode::worker::RemoteWorker;
use sift_encode::{Encoder, Ranker, Running, Submitted, Urgency, WorkerFault, scores, vectors};
use sift_proto::message::{Message, Model, ModelWork, Timing};
use sift_testkit::encoder::Fake;
use sift_testkit::ranker::FakeRanker;
use sift_testkit::tiny::id;
use sift_testkit::vouched::trusted;
use sift_testkit::worker::Serving;

use crate::{TOKEN, Talk, Tested, finished, greeting_then, joined, opened, patient, ready, said};

const UNWHOLE_SCORES: &str =
    "the ranking model answered with scores that are missing or not numbers: check the model folder";

fn model(width: u32) -> Model {
    Model {
        front: ContentHash::of(b"front"),
        weights: ContentHash::of(b"weights"),
        width,
        most_tokens: 4096,
        most_rows: 64,
        work: ModelWork::Embeds,
        device: "none".to_owned(),
        timing: Timing::default(),
    }
}

struct Thin {
    model: Model,
}

impl Running for Thin {
    fn model(&self) -> &Model {
        &self.model
    }
}

impl Encoder for Thin {
    fn tokens(&self, _text: &str, _query: bool) -> Result<Vec<u32>, WorkerFault> {
        Ok(Vec::new())
    }

    fn submit(&self, _rows: Vec<Vec<u32>>, _urgency: Urgency) -> Result<Submitted, WorkerFault> {
        Ok(Submitted::new(|| Ok(vec![vec![1.0]])))
    }
}

struct Skewed {
    model: Model,
    answer: Vec<f32>,
}

impl Running for Skewed {
    fn model(&self) -> &Model {
        &self.model
    }
}

impl Encoder for Skewed {
    fn tokens(&self, _text: &str, _query: bool) -> Result<Vec<u32>, WorkerFault> {
        Ok(Vec::new())
    }

    fn submit(&self, rows: Vec<Vec<u32>>, _urgency: Urgency) -> Result<Submitted, WorkerFault> {
        let answer = self.answer.clone();
        Ok(Submitted::new(move || Ok(rows.iter().map(|_| answer.clone()).collect())))
    }
}

impl Ranker for Thin {
    fn pair(&self, _query: &str, _passage: &str) -> Result<Vec<u32>, WorkerFault> {
        Ok(Vec::new())
    }

    fn rank(&self, _pairs: Vec<Vec<u32>>, _urgency: Urgency) -> Result<Vec<f32>, WorkerFault> {
        Ok(vec![1.0])
    }
}

#[test]
fn a_worker_fault_shows_its_cause_and_its_bounded_wait() {
    assert_eq!(WorkerFault::Unreachable("a".to_owned()).to_string(), "a");
    assert_eq!(WorkerFault::Ended("b".to_owned()).to_string(), "b");
    assert_eq!(WorkerFault::Refused("c".to_owned()).to_string(), "c");
    assert_eq!(WorkerFault::Late(Duration::from_millis(5)).to_string(), "the model worker did not answer within 5 ms");
    let long = WorkerFault::Late(Duration::from_mins(10)).to_string();
    assert_eq!(long, "the model worker did not answer within 10 min");
}

#[test]
fn an_encoder_that_only_submits_encodes_through_its_submission() -> Tested {
    let thin = Thin { model: model(1) };
    assert_eq!(thin.encode(vec![vec![1, 2]], Urgency::Bulk)?, [vec![1.0]]);
    assert_eq!(thin.submit(vec![vec![1, 2]], Urgency::Bulk)?.finish()?, [vec![1.0]]);
    Ok(())
}

#[test]
fn a_running_role_without_a_fault_is_not_broken() {
    assert_eq!(Fake::new("m").broken(), None);
}

#[test]
fn checked_vectors_pass_a_whole_answer_and_refuse_a_short_one() -> Tested {
    let fake = Fake::new("m");
    let good = vectors(&fake, vec![vec![1], vec![2]], Urgency::Bulk)?;
    assert_eq!(good.iter().map(Vec::len).collect::<Vec<_>>(), [128, 128]);
    let thin = Thin { model: model(2) };
    assert_eq!(
        said(vectors(&thin, vec![vec![1]], Urgency::Bulk)).as_deref(),
        Some(
            "the model answered with vectors that are missing, of another width, not numbers or not of length one: \
             check the model folder, then sync again"
        )
    );
    Ok(())
}

#[test]
fn checked_vectors_refuse_a_vector_that_is_not_of_length_one() -> Tested {
    let unwhole = "the model answered with vectors that are missing, of another width, not numbers or not of length one: \
                   check the model folder, then sync again";
    for answer in [vec![0.0, 0.0], vec![2.0, 0.0], vec![0.6, 0.6], vec![f32::NAN, 1.0], vec![f32::INFINITY, 0.0]] {
        let skewed = Skewed { model: model(2), answer: answer.clone() };
        assert_eq!(
            said(vectors(&skewed, vec![vec![1], vec![2]], Urgency::Bulk)).as_deref(),
            Some(unwhole),
            "{answer:?}"
        );
    }
    for answer in [vec![1.0, 0.0], vec![0.6, 0.8], vec![-0.7, 0.72]] {
        let unit = Skewed { model: model(2), answer: answer.clone() };
        assert_eq!(vectors(&unit, vec![vec![1], vec![2]], Urgency::Bulk)?, [answer.clone(), answer]);
    }
    Ok(())
}

#[test]
fn rows_without_a_token_or_longer_than_the_model_takes_are_refused_before_they_are_sent() -> Tested {
    let unfit = "a text became no token or more tokens than the model takes: use the same model folder on both ends";
    let fake = Fake::new("m");
    let longest = usize::try_from(fake.model().most_tokens)?;
    assert_eq!(said(vectors(&fake, vec![vec![1], Vec::new()], Urgency::Bulk)).as_deref(), Some(unfit));
    assert_eq!(said(vectors(&fake, vec![vec![1; longest.saturating_add(1)]], Urgency::Bulk)).as_deref(), Some(unfit));
    assert_eq!(said(scores(&FakeRanker::new("r"), vec![Vec::new()], Urgency::Bulk)).as_deref(), Some(unfit));
    assert_eq!(vectors(&fake, vec![vec![1; longest]], Urgency::Bulk)?.len(), 1);
    assert_eq!(fake.encoded().rows, 1);
    Ok(())
}

#[test]
fn a_call_answered_with_a_refusal_is_an_error_and_the_worker_goes_on() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        let Some(Message::Encode { call: empty, .. }) = talk.hear()? else { return Err("an encode".to_owned()) };
        talk.say(&Message::Refused { id: empty.id, reason: "a row holds no token".to_owned() })?;
        let Some(Message::Rank { call: ranked, .. }) = talk.hear()? else { return Err("a rank".to_owned()) };
        talk.say(&Message::Refused { id: ranked.id, reason: "this model embeds".to_owned() })?;
        let Some(Message::Encode { call: fine, .. }) = talk.hear()? else { return Err("an encode".to_owned()) };
        talk.say(&Message::Vectors { id: fine.id, width: 3, values: vec![1.0, 0.0, 0.0] })?;
        talk.drain()
    })?;
    let worker = joined(&address, &package)?;
    let refused = worker.encode(vec![vec![1, 2]], Urgency::Bulk);
    assert_eq!(refused, Err(WorkerFault::Refused("a row holds no token".to_owned())));
    assert_eq!(worker.rank(vec![vec![1]], Urgency::Bulk), Err(WorkerFault::Refused("this model embeds".to_owned())));
    assert_eq!(worker.broken(), None);
    assert_eq!(worker.encode(vec![vec![1, 2]], Urgency::Bulk)?, [vec![1.0, 0.0, 0.0]]);
    drop(worker);
    finished(server)?;
    Ok(())
}

#[test]
fn checked_scores_pass_a_whole_answer_and_refuse_a_short_one() -> Tested {
    let ranker = FakeRanker::new("r");
    let good = scores(&ranker, vec![vec![1], vec![1, 2]], Urgency::Bulk)?;
    assert_eq!(good, [0.0, 0.0]);
    let thin = Thin { model: model(0) };
    assert_eq!(said(scores(&thin, vec![vec![1], vec![2]], Urgency::Bulk)).as_deref(), Some(UNWHOLE_SCORES));
    Ok(())
}

#[test]
fn a_score_that_is_no_number_is_refused() -> Tested {
    let (_folder, package) = opened(None)?;
    let odd = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY];
    let ranking = Model { width: 0, work: ModelWork::Ranks, most_rows: 100, ..ready(&package) };
    let (address, server) = greeting_then(ranking, move |mut talk| {
        for score in odd {
            let Some(Message::Rank { call, .. }) = talk.hear()? else { return Err("a rank".to_owned()) };
            talk.say(&Message::Scores { id: call.id, values: vec![0.5, score] })?;
        }
        talk.drain()
    })?;
    let worker = RemoteWorker::new(&address, TOKEN).joined(&package, &trusted()?, &patient())?;
    for score in odd {
        let refused = said(scores(&worker, vec![vec![1], vec![2]], Urgency::Bulk));
        assert_eq!(refused.as_deref(), Some(UNWHOLE_SCORES), "{score}");
    }
    drop(worker);
    finished(server)?;
    Ok(())
}

#[test]
fn a_text_longer_than_the_model_takes_is_cut_to_what_it_takes() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), Talk::drain)?;
    let worker = RemoteWorker::new(&address, TOKEN).joined(&package, &trusted()?, &patient())?;
    let most = usize::try_from(package.formula().most_tokens)?;
    let long = "cedar ".repeat(most.saturating_add(10));
    assert_eq!([worker.tokens(&long, false)?.len(), worker.tokens(&long, true)?.len()], [most; 2]);
    drop(worker);
    finished(server)?;
    Ok(())
}

fn first_of(pair: &[u32]) -> f32 {
    pair.first().and_then(|first| u16::try_from(*first).ok()).map_or(f32::NAN, f32::from)
}

#[test]
fn a_rank_call_over_the_stated_limit_reaches_the_worker_in_parts_and_comes_back_in_order() -> Tested {
    let (_folder, package) = opened(None)?;
    let ranking = Model { width: 0, work: ModelWork::Ranks, most_rows: 100, ..ready(&package) };
    let (address, server) = greeting_then(ranking, |mut talk| {
        while let Some(message) = talk.hear()? {
            let Message::Rank { call, pairs } = message else { return Err("a rank".to_owned()) };
            talk.say(&Message::Scores { id: call.id, values: pairs.iter().map(|pair| first_of(pair)).collect() })?;
        }
        Ok(talk.seen)
    })?;
    let worker = RemoteWorker::new(&address, TOKEN).joined(&package, &trusted()?, &patient())?;
    for count in [250, 100] {
        let asked: Vec<Vec<u32>> = (0..count).map(|number| vec![number]).collect();
        let expected: Vec<f32> = (0..u16::try_from(count)?).map(f32::from).collect();
        assert_eq!(scores(&worker, asked, Urgency::Bulk)?, expected);
    }
    drop(worker);
    let sizes: Vec<usize> = finished(server)?
        .iter()
        .filter_map(|message| {
            let Message::Rank { pairs, .. } = message else { return None };
            Some(pairs.len())
        })
        .collect();
    assert_eq!(sizes, [100, 100, 50, 100]);
    Ok(())
}

#[test]
fn an_urgent_rank_call_over_the_limit_shares_its_time_among_its_parts() -> Tested {
    let (_folder, package) = opened(None)?;
    let ranking = Model { width: 0, work: ModelWork::Ranks, most_rows: 100, ..ready(&package) };
    let (address, server) = greeting_then(ranking, |mut talk| {
        while let Some(message) = talk.hear()? {
            let Message::Rank { call, pairs } = message else { return Err("a rank".to_owned()) };
            talk.say(&Message::Scores { id: call.id, values: vec![0.5; pairs.len()] })?;
        }
        Ok(talk.seen)
    })?;
    let worker = RemoteWorker::new(&address, TOKEN).joined(&package, &trusted()?, &patient())?;
    let within = Urgency::Within(Duration::from_mins(1));
    assert_eq!(scores(&worker, vec![vec![1]; 250], within)?.len(), 250);
    assert_eq!(scores(&worker, vec![vec![1]; 100], within)?.len(), 100);
    assert_eq!(scores(&worker, Vec::new(), within)?, Vec::<f32>::new());
    drop(worker);
    let budgets: Vec<u32> = finished(server)?
        .iter()
        .filter_map(|message| {
            let Message::Rank { call, .. } = message else { return None };
            Some(call.budget_ms)
        })
        .collect();
    assert_eq!(budgets, [20_000, 20_000, 20_000, 60_000]);
    Ok(())
}

#[test]
fn checked_vectors_over_the_stated_limit_are_encoded_in_parts_and_joined_in_order() -> Tested {
    let fake = Fake::new("m");
    let rows: Vec<Vec<u32>> = (0..130).map(|number| vec![number]).collect();
    let whole = vectors(&fake, rows.clone(), Urgency::Bulk)?;
    let single = rows.into_iter().map(|row| vectors(&fake, vec![row], Urgency::Bulk).map(|mut one| one.remove(0)));
    assert_eq!(whole, single.collect::<Result<Vec<_>, _>>()?);
    assert_eq!((fake.widest(), fake.encoded().rows), (64, 260));
    Ok(())
}

#[test]
fn a_model_that_takes_no_rows_in_a_call_is_refused_before_any_call() {
    let thin = Thin { model: Model { most_rows: 0, ..model(1) } };
    let rowless = "the model worker takes no rows in a call: use the same sift on both ends";
    assert_eq!(said(vectors(&thin, vec![vec![1]], Urgency::Bulk)).as_deref(), Some(rowless));
    assert_eq!(said(scores(&thin, vec![vec![1]], Urgency::Bulk)).as_deref(), Some(rowless));
}

#[test]
fn a_worker_pairs_and_ranks_through_a_ranking_worker() -> Tested {
    let (_folder, package) = opened(None)?;
    let served = Serving::ranking(package.name(), TOKEN, "r")?;
    let worker = RemoteWorker::new(&served.address, TOKEN).joined(&package, &trusted()?, &patient())?;
    let pair = worker.pair("amber", "cedar")?;
    let (amber, cedar) = (id("amber").ok_or("a word")?, id("cedar").ok_or("a word")?);
    assert_eq!(pair, [1, amber, 2, cedar, 2]);
    assert_eq!(worker.rank(vec![vec![1], vec![1, 2]], Urgency::Bulk)?, [1.0, 2.0]);
    drop(worker);
    Ok(())
}

#[test]
fn a_rank_answered_with_another_kind_or_a_wrong_count_is_an_error() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        let wrong: [fn(u64) -> Message; 2] = [
            |id| Message::Vectors { id, width: 3, values: vec![1.0; 3] },
            |id| Message::Scores { id, values: vec![1.0] },
        ];
        for answer in wrong {
            let Some(Message::Rank { call, .. }) = talk.hear()? else { return Err("a rank".to_owned()) };
            talk.say(&answer(call.id))?;
        }
        talk.drain()
    })?;
    let worker = RemoteWorker::new(&address, TOKEN).joined(&package, &trusted()?, &patient())?;
    for _ in 0..2 {
        assert_eq!(
            said(worker.rank(vec![vec![1], vec![2]], Urgency::Bulk)).as_deref(),
            Some("the model worker answered something else than scores")
        );
    }
    drop(worker);
    finished(server)?;
    Ok(())
}

#[test]
fn an_encode_answered_with_a_failure_ends_that_worker_with_the_failures_reason() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        let Some(Message::Encode { call, .. }) = talk.hear()? else { return Err("an encode".to_owned()) };
        talk.say(&Message::Failed { id: call.id, reason: "out of memory".to_owned() })?;
        talk.drain()
    })?;
    let worker = joined(&address, &package)?;
    let rows = vec![vec![1, 2], vec![1, 3]];
    assert_eq!(worker.broken(), None);
    assert_eq!(worker.encode(rows.clone(), Urgency::Bulk), Err(WorkerFault::Ended("out of memory".to_owned())));
    assert_eq!(worker.broken(), Some(WorkerFault::Ended("out of memory".to_owned())));
    assert_eq!(worker.encode(rows, Urgency::Bulk), Err(WorkerFault::Ended("out of memory".to_owned())));
    drop(worker);
    finished(server)?;
    Ok(())
}

#[test]
fn a_rank_answered_with_a_failure_ends_that_worker_with_the_failures_reason() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        let Some(Message::Rank { call, .. }) = talk.hear()? else { return Err("a rank".to_owned()) };
        talk.say(&Message::Failed { id: call.id, reason: "out of memory".to_owned() })?;
        talk.drain()
    })?;
    let worker = RemoteWorker::new(&address, TOKEN).joined(&package, &trusted()?, &patient())?;
    let pairs = vec![vec![1], vec![2]];
    assert_eq!(worker.rank(pairs.clone(), Urgency::Bulk), Err(WorkerFault::Ended("out of memory".to_owned())));
    assert_eq!(worker.broken(), Some(WorkerFault::Ended("out of memory".to_owned())));
    assert_eq!(worker.rank(pairs, Urgency::Bulk), Err(WorkerFault::Ended("out of memory".to_owned())));
    drop(worker);
    finished(server)?;
    Ok(())
}
