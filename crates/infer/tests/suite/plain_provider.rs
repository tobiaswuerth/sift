use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ort::session::builder::SessionBuilder;
use sift_core::held::locked;
use sift_infer::session::provider::{GraphAsked, GraphProvider};
use sift_infer::session::{Breakdown, Runtime};
use sift_testkit::latch::Latch;

use crate::routes::RTX_PROVIDER;
use crate::session::runtime;

const WAIT: Duration = Duration::from_secs(8);

pub(crate) struct PlainProvider {
    attached: AtomicU32,
    held_at: AtomicU32,
    told: SyncSender<()>,
    reached: Mutex<Receiver<()>>,
    gate: Mutex<Arc<Latch>>,
}

impl Default for PlainProvider {
    fn default() -> Self {
        let (told, reached) = sync_channel(1);
        let (attached, held_at) = (AtomicU32::new(0), AtomicU32::new(0));
        Self { attached, held_at, told, reached: Mutex::new(reached), gate: Mutex::default() }
    }
}

impl PlainProvider {
    pub(crate) fn hold_at(&self, session: u32) {
        *locked(&self.gate) = Arc::default();
        self.held_at.store(session, Ordering::SeqCst);
    }

    pub(crate) fn reached(&self) -> Result<(), RecvTimeoutError> {
        locked(&self.reached).recv_timeout(WAIT)
    }

    pub(crate) fn release(&self) {
        locked(&self.gate).release();
    }
}

impl GraphProvider for PlainProvider {
    fn attached(&self, builder: SessionBuilder, asked: &GraphAsked<'_>) -> Result<SessionBuilder, Breakdown> {
        fs::create_dir_all(asked.kernels)?;
        fs::write(asked.kernels.join("compiled"), b"kernels")?;
        let session = self.attached.fetch_add(1, Ordering::SeqCst).saturating_add(1);
        if session == self.held_at.load(Ordering::SeqCst) {
            let gate = Arc::clone(&locked(&self.gate));
            self.told.send(()).map_err(std::io::Error::other)?;
            assert!(!gate.closed_after(WAIT), "never released");
        }
        Ok(builder)
    }
}

pub(crate) struct PlainRoute {
    pub(crate) provider: Arc<PlainProvider>,
    pub(crate) runtime: Runtime,
    libraries: tempfile::TempDir,
}

impl PlainRoute {
    pub(crate) fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let (libraries, provider) = (tempfile::tempdir()?, Arc::new(PlainProvider::default()));
        fs::write(libraries.path().join(RTX_PROVIDER), b"a provider")?;
        let served: Arc<dyn GraphProvider> = Arc::<PlainProvider>::clone(&provider);
        let runtime = runtime()?.provided(libraries.path(), served);
        Ok(Self { provider, runtime, libraries })
    }

    pub(crate) fn libraries(&self) -> PathBuf {
        self.libraries.path().to_owned()
    }

    pub(crate) fn sessions_opened(&self) -> u32 {
        self.provider.attached.load(Ordering::SeqCst)
    }
}
