use sift_core::rows::RowSet;
use sift_core::wire::Damaged;
use sift_store::container::{Container, Packer};
use sift_store::failure::Failure;
use sift_store::files::Io;

pub(crate) const BLANKS: &str = "blanks";

#[must_use]
pub fn blank(bytes: &[u8]) -> bool {
    bytes.iter().all(|byte| *byte == 0)
}

pub(crate) fn note(blanks: &mut RowSet, row: u32, code: &[u8]) {
    if blank(code) {
        blanks.insert(row);
    }
}

pub(crate) fn pour(packer: &mut Packer, blanks: &RowSet) -> Result<(), Failure> {
    if blanks.count() == 0 {
        return Ok(());
    }
    packer.section(BLANKS)?;
    packer.write(&blanks.encode())
}

pub(crate) fn listed(container: &Container, io: Io<'_>, rows: u32) -> Result<RowSet, Failure> {
    if container.length(BLANKS) == 0 {
        return Ok(RowSet::default());
    }
    let listed = RowSet::decode(&container.whole(io, BLANKS)?).map_err(|Damaged| container.damaged())?;
    if listed.rows() == rows { Ok(listed) } else { Err(container.damaged()) }
}
