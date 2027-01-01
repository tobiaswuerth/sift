use sift_core::page::DecoderTask;
use sift_infer::tether::STUCK_EXIT;
use sift_proto::calls::{CallWork, CropAsked};
use sift_proto::page::Picture;
use sift_proto::worker::{ModelKind, WorkerNews, WorkerOrder};
use sift_testkit::stuck::{stuck_on, stuck_on_black};
use sift_testkit::tiny::{TinyModel, id, packaged};
use sift_testkit::tiny_layout::{CellScores, PLAN_SIDE};

use crate::Tested;
use crate::layout_package::layout_bench;
use crate::reading_decoder::bench;
use crate::talk::{Ended, HELD, Talk, called, greeted};

const PARTED: &str = "sift-model: the caller is gone and the model did not come to an end within 1 s: the program ends \
                      without it\n";
const PAGES: u64 = 3;
const READER: u32 = 2;

fn assert_stuck(ended: &Ended) {
    assert_eq!((ended.code, ended.errors.as_str()), (Some(i32::from(STUCK_EXIT)), PARTED));
}

fn black_page() -> Result<Picture, Box<dyn std::error::Error>> {
    let side = u32::try_from(PLAN_SIDE)?;
    let pixels = vec![0; PLAN_SIDE.saturating_mul(PLAN_SIDE).saturating_mul(3)];
    Ok(Picture::new(side, side, pixels)?)
}

#[test]
fn a_worker_whose_call_never_ends_ends_itself_once_its_agent_is_gone() -> Tested {
    let folder = tempfile::tempdir()?;
    let ranker = stuck_on(&packaged(folder.path(), TinyModel::Ranker)?, "quartz")?;
    let mut talk = greeted()?;
    talk.loaded(HELD, ModelKind::Ranking, &ranker)?;
    let pairs = vec![vec![id("quartz").ok_or("a word")?]];
    talk.tell(&called(1, HELD, CallWork::Rank { pairs }))?;
    assert_stuck(&talk.finish()?);
    Ok(())
}

#[test]
fn a_worker_whose_page_never_ends_ends_itself_once_its_agent_is_gone_whatever_waits_behind() -> Tested {
    let (reading, layout) = (bench()?, layout_bench(PLAN_SIDE, CellScores::Varied)?);
    let layout = stuck_on_black(&layout.folder())?;
    let mut talk = greeted()?;
    talk.loaded(HELD, ModelKind::Layout, &layout)?;
    talk.loaded(READER, ModelKind::Reading, &reading.folder())?;
    for call in 1..=PAGES {
        talk.tell(&called(call, HELD, CallWork::Outline { pages: vec![black_page()?], lines: None }))?;
    }
    assert_eq!(talk.hear()?, WorkerNews::Waits { model: HELD });
    talk.tell(&WorkerOrder::Turn { model: HELD })?;
    let crops = vec![CropAsked { task: DecoderTask::Text, picture: black_page()? }];
    talk.tell(&called(PAGES + 1, READER, CallWork::Read { crops }))?;
    talk.tell(&WorkerOrder::Turn { model: READER })?;
    assert_stuck(&talk.finish()?);
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_worker_whose_program_is_gone_before_it_starts_itself_anew_without_telemetry_says_so_and_fails() -> Tested {
    use sift_testkit::programs::{PROGRAM_AS_INPUT, vanished};
    let folder = tempfile::tempdir()?;
    let mut worker = std::process::Command::new(PROGRAM_AS_INPUT);
    worker.stdin(vanished(std::path::Path::new(env!("CARGO_BIN_EXE_sift-model")), folder.path())?);
    let ended = worker.env(sift_start::RUNTIME_TELEMETRY, "0").output()?;
    let said = String::from_utf8(ended.stderr)?;
    assert_eq!((ended.status.code(), said.as_str()), (Some(1), "sift-model: No such file or directory (os error 2)\n"));
    Ok(())
}

#[test]
fn an_idle_worker_that_holds_models_ends_in_silence_once_its_agent_is_gone() -> Tested {
    let folder = tempfile::tempdir()?;
    let (reading, embedding) = (bench()?, packaged(folder.path(), TinyModel::Qwen3)?);
    let mut talk: Talk = greeted()?;
    talk.loaded(HELD, ModelKind::Embedding, &embedding)?;
    talk.loaded(READER, ModelKind::Reading, &reading.folder())?;
    let ended = talk.finish()?;
    assert_eq!((ended.code, ended.errors.as_str()), (Some(0), ""));
    Ok(())
}
