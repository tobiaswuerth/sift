use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

pub(crate) struct Feed {
    from: Receiver<Vec<u8>>,
    held: VecDeque<u8>,
    patience: Option<Duration>,
}

impl Feed {
    pub(crate) const fn new(from: Receiver<Vec<u8>>, patience: Option<Duration>) -> Self {
        Self { from, held: VecDeque::new(), patience }
    }
}

impl Read for Feed {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.held.is_empty() {
            let chunk = match self.patience {
                Some(patience) => match self.from.recv_timeout(patience) {
                    Ok(chunk) => Some(chunk),
                    Err(RecvTimeoutError::Disconnected) => None,
                    Err(RecvTimeoutError::Timeout) => return Err(io::ErrorKind::TimedOut.into()),
                },
                None => self.from.recv().ok(),
            };
            let Some(chunk) = chunk else { return Ok(0) };
            self.held.extend(chunk);
        }
        self.held.read(buf)
    }
}

pub(crate) struct Mouth {
    pub(crate) sender: Sender<Vec<u8>>,
    pub(crate) takes: Option<usize>,
}

impl Write for Mouth {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let unheard = || io::Error::other("the agent no longer listens");
        if self.takes == Some(0) {
            return Err(unheard());
        }
        self.sender.send(buf.to_vec()).map_err(|_lost| unheard())?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.takes = self.takes.map(|left| left.saturating_sub(1));
        Ok(())
    }
}
