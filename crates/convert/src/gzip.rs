use std::io::{self, Read};

use flate2::read::MultiGzDecoder;

use crate::fault::ConvertFault;

const MOST_GUNZIPPED: u64 = 512 << 20;
const TOO_MUCH_GUNZIPPED: &str = "it unpacks to more than 512 MiB";
const TAR_INSIDE: &str = ".tar";

pub(crate) struct Gunzipped<R> {
    stream: MultiGzDecoder<R>,
    left: u64,
}

impl<R: Read> Read for Gunzipped<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.stream.read(buf)?;
        let spent = u64::try_from(read).unwrap_or(u64::MAX);
        self.left = self.left.checked_sub(spent).ok_or_else(|| io::Error::other(TOO_MUCH_GUNZIPPED))?;
        Ok(read)
    }
}

pub(crate) fn unpacked<R: Read>(source: R) -> Gunzipped<R> {
    Gunzipped { stream: MultiGzDecoder::new(source), left: MOST_GUNZIPPED }
}

pub(crate) fn whole(mut stream: impl Read, most: u64) -> Result<Option<Vec<u8>>, ConvertFault> {
    let mut bytes = Vec::new();
    let read = stream.by_ref().take(most.saturating_add(1)).read_to_end(&mut bytes);
    let read = read.map_err(|error| ConvertFault::Refused(format!("cannot be unpacked: {error}")))?;
    Ok((u64::try_from(read).unwrap_or(u64::MAX) <= most).then_some(bytes))
}

pub(crate) fn inner(path: &str) -> String {
    let leaf = path.rsplit('/').next().unwrap_or(path);
    let (stem, extension) = leaf.rsplit_once('.').unwrap_or((leaf, ""));
    if extension.eq_ignore_ascii_case("tgz") { format!("{stem}{TAR_INSIDE}") } else { stem.to_owned() }
}

pub(crate) fn holds_tar(inner: &str) -> bool {
    inner.to_ascii_lowercase().ends_with(TAR_INSIDE)
}
