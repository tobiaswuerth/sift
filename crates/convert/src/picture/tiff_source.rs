use std::io::{self, Cursor, Read, Seek, SeekFrom};

use sift_core::num::{far, wide};

pub(super) struct TiffSource<'a> {
    file: Cursor<&'a [u8]>,
    head: Vec<u8>,
}

impl<'a> TiffSource<'a> {
    pub(super) const fn headed(file: &'a [u8], head: Vec<u8>) -> Self {
        Self { file: Cursor::new(file), head }
    }
}

impl Read for TiffSource<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let at = self.file.position();
        let Some(mut head) = self.head.get(far(at)..).filter(|head| !head.is_empty()) else {
            return self.file.read(buf);
        };
        let read = head.read(buf)?;
        self.file.set_position(at.saturating_add(wide(read)));
        Ok(read)
    }
}

impl Seek for TiffSource<'_> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.file.seek(pos)
    }
}
