use std::convert::Infallible;
use std::io;
use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

use sift_core::num::far;
use sift_core::time::Clock;
use tokio::runtime::Runtime;
use tokio::sync::{AcquireError, OwnedSemaphorePermit, Semaphore, TryAcquireError, watch};
use tokio::task::{JoinHandle, block_in_place, yield_now};

use crate::arrivals::{Arrivals, Arriving, Opening};
use crate::http::connection::{Admittance, Connection, DoorWaits, Reception};

const MOST_CALLS: usize = 64;
const MOST_CONNECTIONS: u32 = 256;
const DOOR_THREADS: usize = 2;

pub(crate) struct Listening {
    runtime: Option<Runtime>,
    entrances: Vec<Entrance>,
    connections: Vec<Arc<Semaphore>>,
    accepting: Vec<JoinHandle<Infallible>>,
    clock: Arc<dyn Clock>,
    waits: DoorWaits,
    leaving: watch::Sender<bool>,
}

#[derive(Clone)]
struct Entrance {
    arrivals: Arc<dyn Arrivals>,
    connections: Arc<Semaphore>,
    crowd: Arc<Semaphore>,
    connection: Connection,
}

struct Admitted {
    admittance: Admittance,
    held: OwnedSemaphorePermit,
}

struct Tcp(tokio::net::TcpListener);

pub(crate) fn tcp_opening(listener: TcpListener) -> Opening {
    Box::new(move || {
        listener.set_nonblocking(true)?;
        let registered: Box<dyn Arrivals> = Box::new(Tcp(tokio::net::TcpListener::from_std(listener)?));
        Ok(registered)
    })
}

impl Arrivals for Tcp {
    fn arrive(&self) -> Arriving<'_> {
        Box::pin(async move { self.0.accept().await.and_then(|(stream, _)| stream.into_std()) })
    }
}

async fn arrived(arrivals: &dyn Arrivals) -> io::Result<tokio::net::TcpStream> {
    let stream = arrivals.arrive().await?;
    stream.set_nonblocking(true)?;
    tokio::net::TcpStream::from_std(stream)
}

async fn next_stream(arrivals: &dyn Arrivals, clock: &dyn Clock, pause: Duration) -> tokio::net::TcpStream {
    loop {
        match arrived(arrivals).await {
            Ok(stream) => return stream,
            Err(_) => block_in_place(|| clock.rest(pause)),
        }
        yield_now().await;
    }
}

impl Entrance {
    fn admitted(&self) -> Result<Admitted, TryAcquireError> {
        let served = Arc::clone(&self.connections).try_acquire_owned();
        served.map(|held| Admitted { admittance: Admittance::Open, held }).or_else(|_full| {
            let turned = Arc::clone(&self.crowd).try_acquire_owned()?;
            Ok(Admitted { admittance: Admittance::Crowded, held: turned })
        })
    }

    async fn admit(&self, clock: &dyn Clock) {
        let stream = next_stream(self.arrivals.as_ref(), clock, self.connection.waits.pause).await;
        match self.admitted() {
            Ok(Admitted { admittance, held }) => {
                tokio::spawn(Connection { admittance, ..self.connection.clone() }.serve(stream, held));
            }
            Err(TryAcquireError::NoPermits | TryAcquireError::Closed) => drop(stream),
        }
    }
}

impl Listening {
    pub(crate) fn begin(clock: Arc<dyn Clock>, waits: DoorWaits) -> io::Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(DOOR_THREADS)
            .thread_name("sift-door")
            .enable_io()
            .enable_time()
            .build()?;
        Ok(Self {
            runtime: Some(runtime),
            entrances: Vec::new(),
            connections: Vec::new(),
            accepting: Vec::new(),
            clock,
            waits,
            leaving: watch::Sender::new(false),
        })
    }

    pub(crate) fn serve(&mut self, opening: Opening, reception: Reception) -> io::Result<()> {
        let Some(runtime) = &self.runtime else { return Err(io::Error::other("the door has closed")) };
        let arrivals: Arc<dyn Arrivals> = {
            let _entered = runtime.enter();
            Arc::from(opening()?)
        };
        let [connections, crowd] = [(); 2].map(|()| Arc::new(Semaphore::new(far(MOST_CONNECTIONS.into()))));
        let connection = Connection {
            reception,
            admittance: Admittance::Open,
            calls: Arc::new(Semaphore::new(MOST_CALLS)),
            open: Arc::default(),
            waits: self.waits,
            leaving: self.leaving.subscribe(),
        };
        self.connections.push(Arc::clone(&connections));
        let entrance = Entrance { arrivals, connections, crowd, connection };
        self.accepting.push(self.accept(runtime, &entrance));
        self.entrances.push(entrance);
        Ok(())
    }

    fn accept(&self, runtime: &Runtime, entrance: &Entrance) -> JoinHandle<Infallible> {
        let (entrance, clock) = (entrance.clone(), Arc::clone(&self.clock));
        runtime.spawn(async move {
            loop {
                entrance.admit(clock.as_ref()).await;
            }
        })
    }

    fn stop(&mut self) -> io::Result<()> {
        let accepting = std::mem::take(&mut self.accepting);
        accepting.iter().for_each(JoinHandle::abort);
        let Some(runtime) = &self.runtime else { return Ok(()) };
        runtime.block_on(async move {
            for running in accepting {
                let broken = running.await.err().filter(|ended| !ended.is_cancelled());
                broken.map_or(Ok(()), |ended| Err(io::Error::other(ended)))?;
            }
            Ok(())
        })
    }

    fn drain(&self, drain: Duration) {
        let Some(runtime) = &self.runtime else { return };
        let ended = async {
            for connections in &self.connections {
                drop(connections.acquire_many(MOST_CONNECTIONS).await?);
            }
            Ok::<(), AcquireError>(())
        };
        runtime.block_on(async { tokio::time::timeout(drain, ended).await.ok() });
    }

    pub(crate) fn pause(&mut self) -> io::Result<()> {
        self.stop()?;
        self.drain(self.waits.drain);
        Ok(())
    }

    pub(crate) fn resume(&mut self) {
        let Some(runtime) = &self.runtime else { return };
        self.accepting = self.entrances.iter().map(|entrance| self.accept(runtime, entrance)).collect();
    }

    pub(crate) fn close(&mut self) -> io::Result<()> {
        let accepted = !self.accepting.is_empty();
        let stopped = self.stop();
        self.entrances.clear();
        if accepted {
            self.drain(self.waits.drain);
        }
        self.leaving.send_replace(true);
        self.drain(self.waits.linger);
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_timeout(self.waits.linger);
        }
        stopped
    }
}
