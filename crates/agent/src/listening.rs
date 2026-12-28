use std::io::{self, Read};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_plan::hung::WORKER_SILENT;
use sift_tls::duplex::TlsLink;
use sift_tls::identity::Presented;
use sift_tls::link::{Hurry, Link, PlainLink};

use crate::greeting::{ENGINE_GREETING, EngineArriving, EngineDoor, EngineWires, LinkAtGreeting, Vicinity};

pub struct LoopbackDoor {
    pub listener: TcpListener,
    pub greeting_silence: Duration,
}

impl<L: Link> LinkAtGreeting for L {
    fn greeting(&mut self) -> &mut dyn Read {
        self
    }

    fn greeted(self: Box<Self>) -> io::Result<Box<dyn Read + Send>> {
        self.settle(None, Some(WORKER_SILENT))?;
        Ok(self)
    }
}

fn accepted(listener: &TcpListener) -> io::Result<TcpStream> {
    let (stream, _) = listener.accept()?;
    stream.set_nodelay(true)?;
    Ok(stream)
}

fn wires(link: impl Link, caller: Vicinity) -> EngineWires {
    let ending = link.clone();
    EngineWires { to: Box::new(link.clone()), from: Box::new(link), hang_up: Box::new(move || ending.cut()), caller }
}

impl EngineDoor for LoopbackDoor {
    fn arrived(&mut self) -> io::Result<EngineArriving> {
        let link = PlainLink::over(accepted(&self.listener)?);
        link.settle(Some(self.greeting_silence), Some(WORKER_SILENT))?;
        Ok(Box::new(move || Ok(wires(link, Vicinity::Near))))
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
    Ok(wires(link, Vicinity::Far))
}

impl EngineDoor for TrustedDoor {
    fn arrived(&mut self) -> io::Result<EngineArriving> {
        let stream = accepted(&self.listener)?;
        let (presented, clock) = (self.presented.clone(), Arc::clone(&self.clock));
        Ok(Box::new(move || trusted(stream, &presented, clock)))
    }
}
