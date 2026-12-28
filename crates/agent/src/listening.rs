use std::io;
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::Arc;

use sift_core::time::{Clock, Deadline};
use sift_plan::hung::WORKER_SILENT;
use sift_tls::duplex::{Hurry, TlsLink};
use sift_tls::identity::Presented;

use crate::greeting::{ENGINE_GREETING, EngineArriving, EngineDoor, EngineWires, Vicinity};

pub struct LoopbackDoor {
    pub listener: TcpListener,
}

fn settled(listener: &TcpListener) -> io::Result<TcpStream> {
    let (stream, _) = listener.accept()?;
    stream.set_nodelay(true)?;
    stream.set_write_timeout(Some(WORKER_SILENT))?;
    stream.set_read_timeout(Some(ENGINE_GREETING))?;
    Ok(stream)
}

fn plain(stream: TcpStream) -> io::Result<EngineWires> {
    let (to, ending, greeted) = (stream.try_clone()?, stream.try_clone()?, stream.try_clone()?);
    Ok(EngineWires {
        to: Box::new(to),
        from: Box::new(stream),
        hang_up: Box::new(move || drop(ending.shutdown(Shutdown::Both))),
        settle: Box::new(move || greeted.set_read_timeout(None)),
        caller: Vicinity::Near,
    })
}

impl EngineDoor for LoopbackDoor {
    fn arrived(&mut self) -> io::Result<EngineArriving> {
        let stream = settled(&self.listener)?;
        Ok(Box::new(move || plain(stream)))
    }
}

pub struct TrustedDoor {
    pub listener: TcpListener,
    pub presented: Presented,
    pub clock: Arc<dyn Clock>,
}

fn trusted(stream: TcpStream, presented: &Presented, clock: Arc<dyn Clock>) -> io::Result<EngineWires> {
    let deadline = Deadline::within(clock.as_ref(), ENGINE_GREETING);
    let link = TlsLink::received(stream, presented, Hurry { clock, deadline }).map_err(io::Error::other)?;
    let (ending, greeted) = (link.clone(), link.clone());
    Ok(EngineWires {
        to: Box::new(link.clone()),
        from: Box::new(link),
        hang_up: Box::new(move || ending.cut()),
        settle: Box::new(move || greeted.settle(None, Some(WORKER_SILENT))),
        caller: Vicinity::Far,
    })
}

impl EngineDoor for TrustedDoor {
    fn arrived(&mut self) -> io::Result<EngineArriving> {
        let stream = settled(&self.listener)?;
        let (presented, clock) = (self.presented.clone(), Arc::clone(&self.clock));
        Ok(Box::new(move || trusted(stream, &presented, clock)))
    }
}
