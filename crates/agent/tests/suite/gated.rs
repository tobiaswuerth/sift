use std::io::{self, PipeWriter, Write};
use std::sync::Arc;
use std::time::Duration;

use sift_testkit::latch::Latch;

const LONG: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(crate) struct Gate {
    open: Latch,
    reached: Latch,
}

impl Gate {
    pub(crate) fn release(&self) {
        self.open.release();
    }

    pub(crate) fn assert_reached(&self) {
        assert!(!self.reached.closed_after(LONG), "no order was written to the worker");
    }
}

pub(crate) struct GatedPipe {
    pub(crate) gate: Arc<Gate>,
    pub(crate) to: PipeWriter,
}

impl Write for GatedPipe {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.gate.reached.release();
        self.gate.open.closed_after(LONG);
        self.to.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.to.flush()
    }
}
