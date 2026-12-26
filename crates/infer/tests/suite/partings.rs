use std::io::Read;
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use sift_core::page::PageTask;
use sift_infer::tether::STUCK_EXIT;
use sift_proto::message::{Message, Ticket};
use sift_proto::page::Picture;
use sift_proto::reading::PageMessage;
use sift_proto::stream::{receive, send};
#[cfg(unix)]
use sift_testkit::programs::{PROGRAM_AS_INPUT, vanished};
use sift_testkit::stuck::{stuck_on, stuck_on_black};
use sift_testkit::tiny::{TinyModel, id, packaged};
use sift_testkit::tiny_layout::{CellScores, PLAN_SIDE};

use crate::Tested;
use crate::binary::hello;
use crate::layout_package::layout_bench;
use crate::reading_decoder::bench;
use crate::rig::runtime_folder;

const PARTED: &str = "sift-model: the caller is gone and the model did not come to an end within 1 s: the program ends \
                      without it\n";
const PAGES: u64 = 3;

type End = (Option<i32>, String);

struct Greeted {
    child: Child,
    to: ChildStdin,
    from: ChildStdout,
}

impl Greeted {
    fn begin(package: &Path, layout: Option<&Path>) -> Result<Self, Box<dyn std::error::Error>> {
        let mut command = Command::new(env!("CARGO_BIN_EXE_sift-model"));
        command.arg("--runtime").arg(runtime_folder()?).arg("--package").arg(package).args(["--threads", "2"]);
        if let Some(folder) = layout {
            command.arg("--layout").arg(folder);
        }
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        let (mut to, mut from) = (child.stdin.take().ok_or("stdin")?, child.stdout.take().ok_or("stdout")?);
        send(&mut to, &hello(""))?;
        let greeted = receive(&mut from)?;
        assert!(matches!(greeted, Some(Message::Ready(_))), "{greeted:?}");
        Ok(Self { child, to, from })
    }

    fn forsaken(self, said: &[Message]) -> Result<End, Box<dyn std::error::Error>> {
        let Self { mut child, mut to, mut from } = self;
        said.iter().try_for_each(|message| send(&mut to, message))?;
        drop(to);
        from.read_to_end(&mut Vec::new())?;
        let mut errors = String::new();
        child.stderr.take().ok_or("stderr")?.read_to_string(&mut errors)?;
        Ok((child.wait()?.code(), errors))
    }
}

fn stuck() -> End {
    (Some(i32::from(STUCK_EXIT)), PARTED.to_owned())
}

const fn silent() -> End {
    (Some(0), String::new())
}

fn black_page(id: u64) -> Result<Message, Box<dyn std::error::Error>> {
    let side = u32::try_from(PLAN_SIDE)?;
    let pixels = vec![0; PLAN_SIDE.saturating_mul(PLAN_SIDE).saturating_mul(3)];
    let picture = Picture::new(side, side, pixels)?;
    Ok(Message::Page(PageMessage::Look { id, task: PageTask::Page, picture }))
}

#[test]
fn a_ranking_worker_whose_call_never_ends_ends_itself_once_its_engine_is_gone() -> Tested {
    let folder = tempfile::tempdir()?;
    let ranker = stuck_on(&packaged(folder.path(), TinyModel::Ranker)?, "quartz")?;
    let call = Ticket { id: 1, urgent: true, budget_ms: 0 };
    let asked = Message::Rank { call, pairs: vec![vec![id("quartz").ok_or("a word")?]] };
    assert_eq!(Greeted::begin(&ranker, None)?.forsaken(&[asked])?, stuck());
    Ok(())
}

#[test]
fn a_reading_worker_whose_page_never_ends_ends_itself_once_its_engine_is_gone_whatever_waits_behind() -> Tested {
    let (reading, layout) = (bench()?, layout_bench(PLAN_SIDE, CellScores::Varied)?);
    let layout = stuck_on_black(&layout.folder())?;
    let worker = Greeted::begin(&reading.folder(), Some(&layout))?;
    let pages: Vec<Message> = (1..=PAGES).map(black_page).collect::<Result<_, _>>()?;
    assert_eq!(worker.forsaken(&pages)?, stuck());
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_worker_whose_program_is_gone_before_it_starts_itself_anew_without_telemetry_says_so_and_fails() -> Tested {
    let folder = tempfile::tempdir()?;
    let mut worker = Command::new(PROGRAM_AS_INPUT);
    worker.stdin(vanished(Path::new(env!("CARGO_BIN_EXE_sift-model")), folder.path())?);
    let ended = worker.env(sift_start::RUNTIME_TELEMETRY, "0").output()?;
    let said = String::from_utf8(ended.stderr)?;
    assert_eq!((ended.status.code(), said.as_str()), (Some(1), "sift-model: No such file or directory (os error 2)\n"));
    assert_eq!(ended.stdout, b"");
    Ok(())
}

#[test]
fn an_idle_worker_ends_in_silence_once_its_engine_is_gone() -> Tested {
    let folder = tempfile::tempdir()?;
    for model in [TinyModel::Qwen3, TinyModel::Ranker] {
        let package = packaged(folder.path(), model)?;
        assert_eq!(Greeted::begin(&package, None)?.forsaken(&[])?, silent());
    }
    Ok(())
}

#[test]
fn an_idle_reading_worker_ends_in_silence_once_its_engine_is_gone() -> Tested {
    let (reading, layout) = (bench()?, layout_bench(PLAN_SIDE, CellScores::Varied)?);
    let worker = Greeted::begin(&reading.folder(), Some(&layout.folder()))?;
    assert_eq!(worker.forsaken(&[])?, silent());
    Ok(())
}
