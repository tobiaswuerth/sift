use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Clock, Moment};
use sift_testkit::clock::Still;

const ANSWERS: &str = "sift-agent-answers";

type Hook = Box<dyn FnOnce() + Send>;

struct Armed {
    thread: ThreadId,
    looks: usize,
    hook: Hook,
}

#[derive(Default)]
pub(crate) struct Hooked {
    pub(crate) still: Still,
    armed: Mutex<Option<Armed>>,
    answered: Mutex<Option<Sender<()>>>,
}

impl Hooked {
    pub(crate) fn arm(&self, looks: usize, hook: impl FnOnce() + Send + 'static) {
        let thread = std::thread::current().id();
        *locked(&self.armed) = Some(Armed { thread, looks, hook: Box::new(hook) });
    }

    pub(crate) fn tell_of_answers(&self, heard: Sender<()>) {
        *locked(&self.answered) = Some(heard);
    }

    fn due(&self) -> Option<Hook> {
        let mut armed = locked(&self.armed);
        let waiting = armed.as_mut().filter(|waiting| waiting.thread == std::thread::current().id())?;
        waiting.looks = waiting.looks.checked_sub(1)?;
        armed.take_if(|spent| spent.looks == 0).map(|spent| spent.hook)
    }
}

impl Clock for Hooked {
    fn now(&self) -> Moment {
        if std::thread::current().name() == Some(ANSWERS) {
            if let Some(heard) = locked(&self.answered).as_ref() {
                let _sent = heard.send(());
            }
        } else if let Some(hook) = self.due() {
            hook();
        }
        self.still.now()
    }

    fn rest(&self, span: Duration) {
        self.still.rest(span);
    }
}

pub(crate) fn hooked() -> Arc<Hooked> {
    Arc::default()
}
