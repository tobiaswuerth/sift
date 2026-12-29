use std::io;
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_testkit::listen::{Acceptor, Guard};

struct Line {
    target: Mutex<String>,
    calls: Mutex<Option<Vec<TcpStream>>>,
    turned_away: AtomicUsize,
    carried: AtomicUsize,
}

pub(crate) struct Relay {
    pub(crate) address: String,
    line: Arc<Line>,
    _guard: Guard,
}

fn end(stream: &TcpStream) {
    drop(stream.shutdown(Shutdown::Both));
}

fn carry(mut from: TcpStream, mut to: TcpStream) {
    drop(io::copy(&mut from, &mut to));
    end(&from);
    end(&to);
}

impl Line {
    fn connected(&self, caller: &TcpStream) -> io::Result<Option<TcpStream>> {
        let mut calls = locked(&self.calls);
        let Some(live) = calls.as_mut() else { return Ok(None) };
        let agent = TcpStream::connect(locked(&self.target).as_str())?;
        agent.set_nodelay(true)?;
        caller.set_nodelay(true)?;
        live.extend([caller.try_clone()?, agent.try_clone()?]);
        self.carried.fetch_add(1, Ordering::SeqCst);
        Ok(Some(agent))
    }

    fn passed(&self, caller: &TcpStream) -> io::Result<()> {
        let Some(agent) = self.connected(caller)? else {
            self.turned_away.fetch_add(1, Ordering::SeqCst);
            return Ok(());
        };
        let (heard, said) = (caller.try_clone()?, agent.try_clone()?);
        let hearing = std::thread::spawn(move || carry(heard, said));
        carry(agent, caller.try_clone()?);
        hearing.join().map_err(|_broke| io::Error::other("the relay broke"))
    }
}

impl Relay {
    pub(crate) fn to(target: &str) -> io::Result<Self> {
        let (turned_away, carried) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let (target, calls) = (Mutex::new(target.to_owned()), Mutex::new(Some(Vec::new())));
        let line = Arc::new(Line { target, calls, turned_away, carried });
        let held = Arc::clone(&line);
        let Acceptor { address, guard } = Acceptor::start(move |caller| drop(held.passed(&caller)))?;
        Ok(Self { address, line, _guard: guard })
    }

    pub(crate) fn cut(&self) {
        locked(&self.line.calls).take().iter().flatten().for_each(end);
    }

    pub(crate) fn mend(&self) {
        *locked(&self.line.calls) = Some(Vec::new());
    }

    pub(crate) fn lead_to(&self, target: &str) {
        target.clone_into(&mut *locked(&self.line.target));
    }

    pub(crate) fn carried(&self) -> usize {
        self.line.carried.load(Ordering::SeqCst)
    }

    pub(crate) fn turned_away(&self) -> usize {
        self.line.turned_away.load(Ordering::SeqCst)
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.cut();
    }
}
