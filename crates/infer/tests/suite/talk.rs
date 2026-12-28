use std::error::Error;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use sift_proto::calls::{AnswerWork, CallHead, CallWork, ModelCall};
use sift_proto::stream::{receive, send};
use sift_proto::worker::{ModelFacts, ModelForm, ModelKind, ModelLoad, VERSION, WorkerNews, WorkerOrder};

use crate::rig::runtime_folder;

pub(crate) const HELD: u32 = 1;

pub(crate) struct Ended {
    pub(crate) code: Option<i32>,
    pub(crate) errors: String,
    pub(crate) news: Vec<WorkerNews>,
}

pub(crate) struct Talk {
    child: Child,
    to: Option<ChildStdin>,
    from: ChildStdout,
}

pub(crate) fn program() -> Result<Command, Box<dyn Error>> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sift-model"));
    command.arg("--runtime").arg(runtime_folder()?);
    Ok(command)
}

impl Talk {
    pub(crate) fn of(mut command: Command) -> Result<Self, Box<dyn Error>> {
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        let (to, from) = (child.stdin.take(), child.stdout.take().ok_or("stdout")?);
        Ok(Self { child, to, from })
    }

    pub(crate) fn begun() -> Result<Self, Box<dyn Error>> {
        Self::of(program()?)
    }

    pub(crate) fn tell(&mut self, order: &WorkerOrder) -> io::Result<()> {
        let to = self.to.as_mut().ok_or_else(|| io::Error::other("the input is closed"))?;
        send(to, order)
    }

    pub(crate) fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        use std::io::Write as _;
        let to = self.to.as_mut().ok_or_else(|| io::Error::other("the input is closed"))?;
        to.write_all(bytes)?;
        to.flush()
    }

    pub(crate) fn hear(&mut self) -> Result<WorkerNews, Box<dyn Error>> {
        loop {
            match receive::<WorkerNews>(&mut self.from)? {
                Some(WorkerNews::Sign(_)) => {}
                Some(news) => return Ok(news),
                None => return Err("the worker said nothing more".into()),
            }
        }
    }

    pub(crate) fn asked(&mut self, order: &WorkerOrder) -> Result<WorkerNews, Box<dyn Error>> {
        self.tell(order)?;
        self.hear()
    }

    pub(crate) fn loaded(&mut self, model: u32, kind: ModelKind, package: &Path) -> Result<ModelFacts, Box<dyn Error>> {
        let answered = self.asked(&loading(model, kind, package, graph_form(), 0))?;
        let WorkerNews::Loaded { model: said, ref facts, .. } = answered else {
            return Err(format!("not loaded: {answered:?}").into());
        };
        if said == model { Ok(facts.clone()) } else { Err(format!("another model was loaded: {said}").into()) }
    }

    pub(crate) fn call(&mut self, id: u64, model: u32, work: CallWork) -> Result<WorkerNews, Box<dyn Error>> {
        self.asked(&called(id, model, work))
    }

    pub(crate) fn answered(&mut self, id: u64, model: u32, work: CallWork) -> Result<AnswerWork, Box<dyn Error>> {
        let said = self.call(id, model, work)?;
        let WorkerNews::Answer(ref answer) = said else { return Err(format!("not answered: {said:?}").into()) };
        if answer.id == id {
            Ok(answer.work.clone())
        } else {
            Err(format!("another call was answered: {said:?}").into())
        }
    }

    pub(crate) fn finish(mut self) -> Result<Ended, Box<dyn Error>> {
        drop(self.to.take());
        let mut out = Vec::new();
        self.from.read_to_end(&mut out)?;
        let mut from = out.as_slice();
        let mut news = Vec::new();
        while let Some(said) = receive::<WorkerNews>(&mut from)? {
            if !matches!(said, WorkerNews::Sign(_)) {
                news.push(said);
            }
        }
        let mut errors = String::new();
        self.child.stderr.take().ok_or("stderr")?.read_to_string(&mut errors)?;
        Ok(Ended { code: self.child.wait()?.code(), errors, news })
    }
}

impl Drop for Talk {
    fn drop(&mut self) {
        drop(self.to.take());
        drop(self.from.read_to_end(&mut Vec::new()));
        drop(self.child.wait());
    }
}

pub(crate) const fn graph_form() -> ModelForm {
    ModelForm::Graph { threads: 1 }
}

pub(crate) fn loading(model: u32, kind: ModelKind, package: &Path, form: ModelForm, size: u32) -> WorkerOrder {
    let package = PathBuf::from(package).to_string_lossy().into_owned();
    WorkerOrder::Load(ModelLoad { model, kind, package, form, size })
}

pub(crate) const fn called(id: u64, model: u32, work: CallWork) -> WorkerOrder {
    WorkerOrder::Call(ModelCall { head: CallHead { id, model, search: false }, work })
}

pub(crate) const fn hello() -> WorkerOrder {
    WorkerOrder::Hello { version: VERSION }
}

pub(crate) fn greeted() -> Result<Talk, Box<dyn Error>> {
    let mut talk = Talk::begun()?;
    let said = talk.asked(&hello())?;
    if said != (WorkerNews::Greeted { version: VERSION }) {
        return Err(format!("not greeted: {said:?}").into());
    }
    Ok(talk)
}
