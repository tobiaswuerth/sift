use std::path::{Path, PathBuf};

use sift_infer::places::first_free;
use sift_proto::calls::{AnswerWork, CallHead, CallWork, ModelCall};
use sift_proto::lengths::RowLengths;
use sift_proto::stream::send;
use sift_proto::worker::{LoadAt, ModelFacts, ModelKind, PictureWindow, WorkerNews, WorkerOrder, WorkerSign};
use sift_testkit::clock::until;
use sift_testkit::tiny::TinyModel;
use sift_testkit::tiny_layout::{CellScores, PLAN_SIDE};

use crate::Tested;
use crate::layout_package::layout_bench;
use crate::plain_provider::PlainRoute;
use crate::rig::{model, model_folder};
use crate::signs::{LOADER_THREAD, Paced0, WAIT, WORKER_THREAD};
use crate::talk::{HELD, called, loading};
use crate::worker::{named_by_contents, place_under, prepared_under};

const RANKS: u32 = 2;
const TAKEN: u64 = 65;
const SEARCHES_THREAD: &str = "sift-model-searches";
const NOT_HELD: &str = "the worker does not hold that model";

const fn sought(id: u64, model: u32, work: CallWork) -> WorkerOrder {
    WorkerOrder::Call(ModelCall { head: CallHead { id, model, search: true }, work })
}

fn encode() -> CallWork {
    CallWork::Encode { rows: vec![vec![3, 4, 5]] }
}

fn rank() -> CallWork {
    CallWork::Rank { pairs: vec![vec![3, 4], vec![5, 6, 7]] }
}

struct Apart {
    route: PlainRoute,
    worker: Paced0,
}

impl Apart {
    fn begun() -> Result<Self, Box<dyn std::error::Error>> {
        let route = PlainRoute::new()?;
        let worker = Paced0::over(route.runtime.clone(), route.libraries())?;
        Ok(Self { route, worker })
    }

    fn tell(&mut self, order: &WorkerOrder) -> Tested {
        Ok(send(&mut self.worker.to, order)?)
    }

    fn load(&mut self, number: u32, kind: ModelKind, package: &Path) -> Result<ModelFacts, Box<dyn std::error::Error>> {
        self.tell(&loading(number, kind, package, prepared_under(package), 0))?;
        let heard = self.worker.hear()?;
        let WorkerNews::Loaded { model, facts, .. } = heard else {
            return Err(format!("not loaded: {heard:?}").into());
        };
        assert_eq!(model, number);
        Ok(facts)
    }

    fn answer(&mut self) -> Result<u64, Box<dyn std::error::Error>> {
        let heard = self.worker.hear()?;
        let WorkerNews::Answer(answer) = heard else { return Err(format!("no answer: {heard:?}").into()) };
        Ok(answer.id)
    }

    fn compiling(&mut self, call: u64) -> Tested {
        self.worker.hold(WORKER_THREAD, 2);
        self.tell(&called(call, HELD, encode()))?;
        Ok(self.worker.reached.recv_timeout(WAIT)?)
    }
}

struct Served {
    _kept: Vec<tempfile::TempDir>,
    embeds: PathBuf,
    ranks: PathBuf,
}

fn served() -> Result<Served, Box<dyn std::error::Error>> {
    let ((text, package, _), (pairs, ranker, _)) = (model(TinyModel::Qwen3)?, model(TinyModel::Ranker)?);
    let (embeds, ranks) = (model_folder(&text, &package), model_folder(&pairs, &ranker));
    Ok(Served { _kept: vec![text, pairs], embeds, ranks })
}

#[test]
fn a_search_is_answered_while_a_bulk_call_of_its_own_model_compiles_and_so_is_its_ranking() -> Tested {
    let (served, mut apart) = (served()?, Apart::begun()?);
    apart.load(HELD, ModelKind::Embedding, &served.embeds)?;
    apart.load(RANKS, ModelKind::Ranking, &served.ranks)?;
    apart.compiling(1)?;
    apart.tell(&sought(2, HELD, encode()))?;
    assert_eq!(apart.answer()?, 2);
    apart.tell(&sought(3, RANKS, rank()))?;
    assert_eq!(apart.answer()?, 3);
    apart.worker.clock.release.release();
    assert_eq!([apart.worker.hear()?, apart.worker.hear()?], [WorkerNews::Aside { model: HELD }, WorkerNews::Back]);
    assert_eq!(apart.answer()?, 1);
    apart.worker.ended()
}

#[test]
fn a_prepared_model_tells_its_lengths_its_one_size_of_a_call_and_that_its_searches_run_apart() -> Tested {
    let (served, mut apart) = (served()?, Apart::begun()?);
    let embeds = apart.load(HELD, ModelKind::Embedding, &served.embeds)?;
    let most = embeds.lengths.most;
    let wanted = ModelFacts {
        package: embeds.package,
        width: 16,
        lengths: RowLengths { most, step: 16, parts: 32 },
        most_rows: 64,
        sizes: vec![4_096],
        window: PictureWindow::default(),
        apart: true,
    };
    assert_eq!(embeds, wanted);
    let ranks = apart.load(RANKS, ModelKind::Ranking, &served.ranks)?;
    let wanted = ModelFacts {
        package: ranks.package,
        width: 1,
        lengths: RowLengths { most: ranks.lengths.most, step: 128, parts: 32 },
        most_rows: 1 << 16,
        sizes: vec![u64::from(ranks.lengths.most) * 20],
        ..wanted
    };
    assert_eq!(ranks, wanted);
    apart.worker.ended()
}

#[test]
fn a_model_counts_as_loaded_once_every_shape_was_run_and_the_worker_signs_how_many_are_until_then() -> Tested {
    let (served, mut apart) = (served()?, Apart::begun()?);
    apart.worker.hold(LOADER_THREAD, 1);
    let form = prepared_under(&served.embeds);
    apart.tell(&loading(HELD, ModelKind::Embedding, &served.embeds, form, 0))?;
    apart.worker.reached.recv_timeout(WAIT)?;
    apart.route.provider.hold_at(2);
    apart.worker.clock.release.release();
    apart.route.provider.reached()?;
    apart.worker.ticks.send(())?;
    let WorkerNews::Sign(WorkerSign { loading, .. }) = apart.worker.hear()? else { return Err("no sign".into()) };
    let [LoadAt { model: HELD, step, steps, prepares: true }] = *loading else {
        return Err(format!("{loading:?}").into());
    };
    assert_eq!((step, steps), (11, 16));
    apart.route.provider.release();
    assert!(matches!(apart.worker.hear()?, WorkerNews::Loaded { model: HELD, .. }));
    apart.worker.ended()
}

#[test]
fn a_model_that_is_put_out_ends_what_is_asked_of_both_of_its_sessions_and_frees_its_place() -> Tested {
    let (served, mut apart) = (served()?, Apart::begun()?);
    apart.load(HELD, ModelKind::Embedding, &served.embeds)?;
    apart.tell(&sought(1, HELD, encode()))?;
    apart.tell(&WorkerOrder::Unload { model: HELD })?;
    assert_eq!(apart.answer()?, 1);
    assert_eq!(apart.worker.hear()?, WorkerNews::Unloaded { model: HELD });
    for order in [called(2, HELD, encode()), sought(3, HELD, encode())] {
        apart.tell(&order)?;
        let WorkerNews::Refused { reason, .. } = apart.worker.hear()? else { return Err("not refused".into()) };
        assert_eq!(reason, NOT_HELD);
    }
    apart.load(HELD, ModelKind::Embedding, &served.embeds)?;
    let second = place_under(&served.embeds, "rows").ancestors().nth(2).map(|folder| folder.join("1"));
    assert_eq!(second.map(|place| place.exists()), Some(false));
    apart.worker.ended()
}

#[test]
fn a_worker_that_is_let_go_answers_the_search_it_works_on_and_closes_its_session_before_it_ends() -> Tested {
    let (served, mut apart) = (served()?, Apart::begun()?);
    apart.load(HELD, ModelKind::Embedding, &served.embeds)?;
    apart.worker.hold(SEARCHES_THREAD, 1);
    apart.tell(&sought(4, HELD, encode()))?;
    apart.worker.reached.recv_timeout(WAIT)?;
    let told = apart.worker.told_until_its_end()?;
    assert!(matches!(told.as_slice(), [WorkerNews::Answer(answer)] if answer.id == 4), "{told:?}");
    Ok(())
}

#[test]
fn a_worker_that_ends_keeps_the_place_of_a_model_until_its_session_of_searches_is_closed() -> Tested {
    let (served, mut apart) = (served()?, Apart::begun()?);
    apart.load(HELD, ModelKind::Embedding, &served.embeds)?;
    let asked = place_under(&served.embeds, "");
    let free = || -> Result<PathBuf, sift_store::failure::Failure> { Ok(first_free(&asked)?.folder().to_owned()) };
    assert_eq!(free()?, asked.with_file_name("1"));
    apart.worker.hold(SEARCHES_THREAD, 1);
    apart.tell(&sought(4, HELD, encode()))?;
    apart.worker.reached.recv_timeout(WAIT)?;
    apart.worker.hold(WORKER_THREAD, 1);
    apart.tell(&WorkerOrder::Bye)?;
    apart.worker.reached.recv_timeout(WAIT)?;
    assert_eq!(free()?, asked.with_file_name("1"), "the place was given up before the session that writes into it");
    apart.worker.clock.release.release();
    apart.worker.ended()?;
    until(|| free().is_ok_and(|place| place == asked.with_file_name("0")));
    Ok(())
}

#[test]
fn a_worker_that_is_sent_more_searches_than_it_takes_answers_those_it_took_and_ends_with_why() -> Tested {
    let (served, mut apart) = (served()?, Apart::begun()?);
    apart.load(HELD, ModelKind::Embedding, &served.embeds)?;
    apart.worker.hold(SEARCHES_THREAD, 1);
    apart.tell(&sought(1, HELD, encode()))?;
    apart.worker.reached.recv_timeout(WAIT)?;
    for id in 2..=TAKEN + 1 {
        apart.tell(&sought(id, HELD, encode()))?;
    }
    let end = apart.worker.heard_until_it_ends_by_itself()?;
    let answer = |news: &WorkerNews| if let WorkerNews::Answer(answer) = news { Some(answer.id) } else { None };
    assert_eq!(end.told.iter().map(answer).collect::<Vec<_>>(), (1..=TAKEN).map(Some).collect::<Vec<_>>());
    let why = end.served.err().map(|error| error.to_string());
    assert_eq!(why.as_deref(), Some("the thread that answers searches ended or has more before it than it takes"));
    Ok(())
}

#[test]
fn a_worker_whose_answer_to_a_search_cannot_be_told_works_on_no_other_and_ends_with_why() -> Tested {
    let (served, mut apart) = (served()?, Apart::begun()?);
    apart.load(HELD, ModelKind::Embedding, &served.embeds)?;
    apart.worker.hold(SEARCHES_THREAD, 1);
    apart.tell(&sought(1, HELD, encode()))?;
    apart.worker.reached.recv_timeout(WAIT)?;
    apart.tell(&sought(2, HELD, encode()))?;
    apart.worker.hold(SEARCHES_THREAD, 2);
    let end = apart.worker.unheard_until_it_ends_by_itself()?;
    assert_eq!(end.reached.try_iter().count(), 0, "a second search was begun whose answer nobody hears");
    assert_eq!(end.served.err().map(|error| error.kind()), Some(std::io::ErrorKind::BrokenPipe));
    Ok(())
}

#[test]
fn a_worker_that_was_let_go_works_on_no_search_behind_one_whose_session_breaks_down() -> Tested {
    let ((folder, _fixture), mut apart) = (of_few_words()?, Apart::begun()?);
    apart.load(HELD, ModelKind::Embedding, &folder)?;
    apart.worker.hold(SEARCHES_THREAD, 1);
    apart.tell(&sought(5, HELD, beyond_its_table()))?;
    apart.tell(&sought(4, HELD, encode()))?;
    apart.worker.reached.recv_timeout(WAIT)?;
    apart.worker.hold(WORKER_THREAD, 1);
    apart.tell(&WorkerOrder::Bye)?;
    apart.worker.reached.recv_timeout(WAIT)?;
    apart.worker.clock.release.release();
    assert_eq!(apart.worker.told_until_its_end()?, []);
    Ok(())
}

#[test]
fn a_ranking_model_ranks_bulk_calls_in_the_session_of_its_searches() -> Tested {
    let (served, mut apart) = (served()?, Apart::begun()?);
    apart.load(RANKS, ModelKind::Ranking, &served.ranks)?;
    apart.tell(&called(8, RANKS, rank()))?;
    assert_eq!(apart.answer()?, 8);
    apart.worker.ended()
}

#[test]
fn a_model_of_pages_is_signed_as_being_prepared_at_its_first_load_and_at_no_later_one() -> Tested {
    let (bench, mut apart) = (layout_bench(PLAN_SIDE, CellScores::Varied)?, Apart::begun()?);
    let order = loading(HELD, ModelKind::Layout, &bench.folder(), prepared_under(&bench.folder()), 1);
    for (session, prepares) in [(1, true), (2, false)] {
        apart.route.provider.hold_at(session);
        apart.tell(&order)?;
        apart.route.provider.reached()?;
        apart.worker.ticks.send(())?;
        let WorkerNews::Sign(WorkerSign { loading, .. }) = apart.worker.hear()? else { return Err("no sign".into()) };
        assert_eq!(loading.iter().map(|load| load.prepares).collect::<Vec<_>>(), [prepares]);
        apart.route.provider.release();
        assert!(matches!(apart.worker.hear()?, WorkerNews::Loaded { model: HELD, .. }));
        apart.tell(&WorkerOrder::Unload { model: HELD })?;
        assert_eq!(apart.worker.hear()?, WorkerNews::Unloaded { model: HELD });
    }
    apart.worker.ended()
}

fn of_few_words() -> Result<(PathBuf, crate::session::Fixture), Box<dyn std::error::Error>> {
    let fixture = crate::session::embedding()?;
    Ok((named_by_contents(&fixture)?, fixture))
}

fn beyond_its_table() -> CallWork {
    CallWork::Encode { rows: vec![vec![1, 4_000]] }
}

#[test]
fn a_search_whose_session_breaks_down_fails_its_call_and_puts_the_whole_model_out() -> Tested {
    let ((folder, _fixture), mut apart) = (of_few_words()?, Apart::begun()?);
    apart.load(HELD, ModelKind::Embedding, &folder)?;
    apart.worker.hold(SEARCHES_THREAD, 1);
    apart.tell(&sought(5, HELD, beyond_its_table()))?;
    apart.tell(&sought(4, HELD, encode()))?;
    apart.worker.reached.recv_timeout(WAIT)?;
    apart.worker.clock.release.release();
    let failed = apart.worker.hear()?;
    let after = apart.worker.hear()?;
    let refused = |news: &WorkerNews| matches!(news, WorkerNews::Refused { call: 4, .. });
    let broke = |news: &WorkerNews| matches!(news, WorkerNews::Failed { call: 5, model: HELD, .. });
    assert!(
        [&failed, &after].into_iter().any(broke) && [&failed, &after].into_iter().any(refused),
        "{failed:?} {after:?}"
    );
    for order in [called(6, HELD, encode()), sought(7, HELD, encode())] {
        apart.tell(&order)?;
        assert!(matches!(apart.worker.hear()?, WorkerNews::Refused { reason, .. } if reason == NOT_HELD));
    }
    assert_eq!(apart.worker.told_until_its_end()?, []);
    Ok(())
}

#[test]
fn a_bulk_call_whose_session_breaks_down_puts_the_session_of_searches_out_with_it() -> Tested {
    let ((folder, _fixture), mut apart) = (of_few_words()?, Apart::begun()?);
    apart.load(HELD, ModelKind::Embedding, &folder)?;
    apart.tell(&called(5, HELD, beyond_its_table()))?;
    assert!(matches!(apart.worker.hear()?, WorkerNews::Failed { call: 5, model: HELD, .. }));
    apart.tell(&sought(7, HELD, encode()))?;
    assert!(matches!(apart.worker.hear()?, WorkerNews::Refused { call: 7, reason } if reason == NOT_HELD));
    assert_eq!(apart.worker.told_until_its_end()?, []);
    Ok(())
}

#[test]
fn a_model_with_one_session_answers_a_search_as_any_other_call() -> Tested {
    let (served, mut apart) = (served()?, Apart::begun()?);
    apart.load(HELD, ModelKind::Embedding, &served.embeds)?;
    apart.tell(&WorkerOrder::Unload { model: HELD })?;
    assert_eq!(apart.worker.hear()?, WorkerNews::Unloaded { model: HELD });
    apart.tell(&loading(HELD, ModelKind::Embedding, &served.embeds, crate::talk::graph_form(), 0))?;
    assert!(matches!(apart.worker.hear()?, WorkerNews::Loaded { facts: ModelFacts { apart: false, .. }, .. }));
    apart.tell(&sought(1, HELD, encode()))?;
    let WorkerNews::Answer(answer) = apart.worker.hear()? else { return Err("no answer".into()) };
    assert!(matches!(answer.work, AnswerWork::Vectors { width: 16, values } if values.len() == 16));
    apart.worker.ended()
}
