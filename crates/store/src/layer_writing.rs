use sift_core::time::Deadline;

use crate::container::Imprint;
use crate::failure::Failure;
use crate::files::Draft;
use crate::spool::Spool;

pub trait LayerWriting<'a, const N: usize>: Sized {
    const SPOOLS: [&'static str; N];

    fn begin(draft: Box<dyn Draft>, spools: [Spool<'a>; N], deadline: Deadline) -> Result<Self, Failure>;

    fn entered(&self) -> u64;

    fn finish(self) -> Result<Imprint, Failure>;
}
