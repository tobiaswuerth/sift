use std::io::{self, Read};

use crate::blocks::{MOST_TEXT, TOO_MUCH_TEXT};

pub(super) struct Metered<R> {
    inner: R,
    left: usize,
}

impl<R> Metered<R> {
    pub(super) const fn new(inner: R) -> Self {
        Self { inner, left: MOST_TEXT }
    }

    pub(super) const fn renew(&mut self) {
        self.left = MOST_TEXT;
    }
}

impl<R: Read> Read for Metered<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 {
            return Err(io::Error::new(io::ErrorKind::FileTooLarge, TOO_MUCH_TEXT));
        }
        let read = self.inner.read(buf)?;
        self.left = self.left.saturating_sub(read);
        Ok(read)
    }
}
