use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;

use sift_core::num::thin;
use sift_infer::loaded::{Loaded, RowsWork};
use sift_infer::prepared_parts::row_parts;
use sift_infer::session::opening::PreparedParts;
use sift_infer::session::padding::RowsShape;
use sift_infer::session::shapes_met::AsideTold;
use sift_infer::session::{Preparing, RowSessions, RowsPreparing, Session, ShapesMade};
use sift_model::package::Package;
use sift_proto::calls::AnswerWork;
use sift_proto::lengths::RowLengths;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::asides::Counted;
use crate::plain_provider::PlainRoute;
use crate::rig::{apart, model, row};

const NEAR: f32 = 1e-2;

struct Prepared {
    route: PlainRoute,
    folder: tempfile::TempDir,
    package: Package,
    exact: Loaded,
    counted: Arc<Counted>,
    searched: Arc<Counted>,
    made: RefCell<Vec<ShapesMade>>,
}

impl Prepared {
    fn of(kind: TinyModel) -> Result<Self, Box<dyn std::error::Error>> {
        let (folder, package, exact) = model(kind)?;
        let (mut route, told, counted) = (PlainRoute::new()?, AsideTold::default(), Arc::new(Counted::default()));
        counted.attend(&told);
        route.runtime = route.runtime.telling(&told);
        Ok(Self { route, folder, package, exact, counted, searched: Arc::default(), made: RefCell::default() })
    }

    fn parts(&self) -> PreparedParts {
        row_parts(self.package.formula(), &self.folder.path().join("prepared"))
    }

    fn opened(&self, preparing: Preparing) -> Result<RowSessions, Box<dyn std::error::Error>> {
        let (parts, told) = (self.parts(), |made: ShapesMade| self.made.borrow_mut().push(made));
        let searched = AsideTold::default();
        self.searched.attend(&searched);
        let asked = RowsPreparing { parts: &parts, preparing, told: &told, searched: &searched };
        Ok(self.route.runtime.prepared(&self.package, &asked)?)
    }
}

fn apart_sessions(opened: RowSessions) -> Result<[Session; 2], Box<dyn std::error::Error>> {
    if let RowSessions::Apart { bulk, searches } = opened {
        Ok([bulk, searches.first])
    } else {
        Err("not apart".into())
    }
}

fn lengths(shapes: &[RowsShape], rows: usize) -> Vec<usize> {
    shapes.iter().filter(|shape| shape.rows == rows).map(|shape| shape.tokens).collect()
}

#[test]
fn the_shapes_of_an_embedding_model_are_its_lone_rows_first_and_then_its_full_calls_each_once() -> Tested {
    let prepared = Prepared::of(TinyModel::Qwen3)?;
    let longest = usize::try_from(prepared.package.formula().longest_row())?;
    let ahead = prepared.parts().ahead;
    let ladder = |parts: u32| RowLengths { most: thin(longest), step: 16, parts }.rungs(1).collect::<Vec<usize>>();
    let (alone, rungs) = (ladder(8), ladder(32));
    let (lone, after) = ahead.split_at(alone.len());
    assert_eq!(lengths(lone, 1), alone);
    let (together, full) = after.split_at(after.len().saturating_sub(rungs.len()));
    let fewer: Vec<RowsShape> =
        alone.iter().map(|tokens| RowsShape { rows: 5.min(2_560 / tokens), tokens: *tokens }).collect();
    let more = alone.iter().map(|tokens| RowsShape { rows: 20.min(2_560 / tokens), tokens: *tokens });
    let once = |shape: &RowsShape| shape.rows > 1 && !fewer.contains(shape);
    let several: Vec<RowsShape> =
        fewer.iter().copied().filter(|shape| shape.rows > 1).chain(more.filter(once)).collect();
    assert_eq!(together, several);
    let wanted: Vec<RowsShape> =
        rungs.iter().map(|tokens| RowsShape { rows: (4_096 / tokens).min(64), tokens: *tokens }).collect();
    assert_eq!(full, wanted);
    Ok(())
}

#[test]
fn a_model_of_rows_runs_every_shape_of_its_set_before_it_serves_and_none_once_it_was_prepared() -> Tested {
    let prepared = Prepared::of(TinyModel::Qwen3)?;
    let of = prepared.parts().ahead.len();
    let [bulk, searches] = apart_sessions(prepared.opened(Preparing::Anew)?)?;
    let made: Vec<ShapesMade> = (0..of).map(|made| ShapesMade { made, of }).collect();
    assert_eq!(*prepared.made.borrow(), made);
    let shapes = [searches.limits().shapes(), bulk.limits().shapes()];
    assert_eq!((shapes.concat(), searches.limits().rows), (prepared.parts().ahead, 20));
    assert!(usize::try_from(prepared.counted.told()[0])? > shapes[1].len());
    let kernels = |part: &str| prepared.parts().folder.join(part).join("compiled").exists();
    assert_eq!((kernels("rows"), kernels("bulk"), prepared.route.sessions_opened()), (true, true, 4));
    drop(prepared.opened(Preparing::Kept)?);
    assert_eq!((prepared.made.borrow().len(), prepared.route.sessions_opened()), (of, 6));
    Ok(())
}

#[test]
fn rows_get_the_vectors_of_the_exact_route_in_full_calls_and_as_lone_rows_of_a_search() -> Tested {
    let mut prepared = Prepared::of(TinyModel::Qwen3)?;
    let mut seeded = Seeded::new(809);
    let rows = [1, 3, 9, 17, 30].map(|words| row(&mut seeded, words)).into_iter().collect::<Result<Vec<_>, _>>()?;
    let wanted = prepared.exact.embed(&rows)?;
    for session in apart_sessions(prepared.opened(Preparing::Anew)?)? {
        let found = Loaded::of(session, &prepared.package).answer(&RowsWork::Encode(rows.clone()))?;
        let AnswerWork::Vectors { width, values } = found else { return Err("no vectors".into()) };
        assert_eq!((usize::try_from(width)?, values.len()), (wanted.len() / rows.len(), wanted.len()));
        assert!(apart(&values, &wanted) < NEAR);
    }
    Ok(())
}

#[test]
fn the_shapes_of_a_search_are_run_at_each_load_and_those_of_bulk_calls_as_they_come() -> Tested {
    let prepared = Prepared::of(TinyModel::Qwen3)?;
    drop(prepared.opened(Preparing::Anew)?);
    let [mut bulk, mut searches] =
        apart_sessions(prepared.opened(Preparing::Kept)?)?.map(|session| Loaded::of(session, &prepared.package));
    let ran = |loaded: &mut Loaded| -> Result<u32, Box<dyn std::error::Error>> {
        let before = prepared.counted.told()[0];
        loaded.answer(&RowsWork::Encode(vec![vec![3, 4, 5]]))?;
        Ok(prepared.counted.told()[0].saturating_sub(before))
    };
    assert_eq!([ran(&mut searches)?, ran(&mut bulk)?, ran(&mut bulk)?], [0, 1, 0]);
    let before = prepared.counted.told();
    for rows in [70, 64, 1] {
        assert_eq!(bulk.embed(&vec![vec![3, 4, 5]; rows])?.len(), rows * 16);
    }
    assert_eq!(prepared.counted.told(), before);
    Ok(())
}

#[test]
fn a_search_of_several_rows_runs_them_at_shapes_it_was_prepared_for() -> Tested {
    let prepared = Prepared::of(TinyModel::Qwen3)?;
    let [mut bulk, mut searches] = apart_sessions(prepared.opened(Preparing::Anew)?)?;
    let before = [prepared.counted.told(), prepared.searched.told()];
    let mut seeded = Seeded::new(7);
    let rows = [2, 5, 20].map(|words| row(&mut seeded, words)).into_iter().collect::<Result<Vec<_>, _>>()?;
    assert_eq!(searches.embed(&rows)?.len(), 3);
    assert_eq!([prepared.counted.told(), prepared.searched.told()], before);
    bulk.embed(&rows)?;
    assert_ne!([prepared.counted.told(), prepared.searched.told()], before);
    Ok(())
}

#[test]
fn a_ranking_model_has_two_sessions_over_one_folder_of_kernels_and_both_meet_its_shapes_at_each_load() -> Tested {
    let mut prepared = Prepared::of(TinyModel::Ranker)?;
    let RowSessions::Searched(sessions) = prepared.opened(Preparing::Anew)? else { return Err("not searched".into()) };
    let (ahead, limits) = (prepared.parts().ahead, sessions.first.limits());
    for rows in [5, 10, 15, 20] {
        assert_eq!(lengths(&ahead, rows).len() * 4, ahead.len(), "{rows} rows");
    }
    let made: Vec<ShapesMade> = (0..ahead.len()).map(|made| ShapesMade { made, of: ahead.len() }).collect();
    assert_eq!(*prepared.made.borrow(), made);
    let thrice = u32::try_from(ahead.len())?.saturating_mul(3);
    assert_eq!((limits.shapes(), sessions.beside.len(), prepared.route.sessions_opened()), (ahead, 1, 3));
    assert_eq!(prepared.searched.told(), [thrice; 2]);
    assert!(prepared.parts().folder.join("rows/compiled").exists());
    let mut seeded = Seeded::new(3);
    let pairs: Vec<Vec<u32>> = (0..100).map(|words| row(&mut seeded, 1 + words % 30)).collect::<Result<_, _>>()?;
    let wanted = prepared.exact.score(&pairs)?;
    let found = Loaded::searching(sessions, &prepared.package).score(&pairs)?;
    assert!(found.len() == 100 && apart(&found, &wanted) < NEAR, "{found:?} {wanted:?}");
    Ok(())
}

#[test]
fn what_is_prepared_is_known_by_the_set_of_its_shapes() -> Tested {
    let prepared = Prepared::of(TinyModel::Qwen3)?;
    let parts = prepared.parts();
    let fewer = PreparedParts { ahead: parts.ahead.iter().skip(1).copied().collect(), ..parts.clone() };
    assert_ne!(parts.shapes(), fewer.shapes());
    assert_eq!(parts.shapes(), row_parts(prepared.package.formula(), Path::new("elsewhere")).shapes());
    Ok(())
}
