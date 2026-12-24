use std::io::{self, BufRead, BufReader, Read};

use flate2::bufread::GzDecoder;

use crate::fault::ConvertFault;

const MEMBER_BEGINS: u8 = 0x1f;
const TAR_INSIDE: &str = ".tar";

pub(crate) struct Gunzipped<R> {
    member: Option<GzDecoder<BufReader<R>>>,
}

impl<R: Read> Read for Gunzipped<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while let Some(member) = &mut self.member {
            let read = member.read(buf)?;
            if read > 0 || buf.is_empty() {
                return Ok(read);
            }
            let further = goes_on(member.get_mut())?;
            let ended = self.member.take().filter(|_| further);
            self.member = ended.map(|ended| GzDecoder::new(ended.into_inner()));
        }
        Ok(0)
    }
}

fn goes_on(rest: &mut impl BufRead) -> io::Result<bool> {
    loop {
        let held = rest.fill_buf()?;
        let padding = held.iter().position(|byte| *byte != 0).unwrap_or(held.len());
        let ended = held.is_empty();
        let next = held.get(padding).copied();
        rest.consume(padding);
        if ended || next.is_some() {
            return Ok(next == Some(MEMBER_BEGINS));
        }
    }
}

pub(crate) fn unpacked<R: Read>(source: R) -> Gunzipped<R> {
    Gunzipped { member: Some(GzDecoder::new(BufReader::new(source))) }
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
