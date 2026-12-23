use std::io::{self, BufRead, BufReader, Read};

use crate::blocks::{MOST_TEXT, TOO_MUCH_TEXT};

const MARKUP: u8 = b'<';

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

pub(super) fn pass_text<R: Read>(source: &mut BufReader<Metered<R>>) -> io::Result<()> {
    let mut passing = true;
    while passing {
        source.get_mut().renew();
        let held = source.fill_buf()?;
        let markup = held.iter().position(|byte| *byte == MARKUP);
        passing = markup.is_none() && !held.is_empty();
        let passed = markup.unwrap_or(held.len());
        source.consume(passed);
    }
    Ok(())
}
