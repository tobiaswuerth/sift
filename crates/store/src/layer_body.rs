use std::ops::Range;
use std::path::Path;

use sift_core::hash::ContentHash;
use sift_core::time::Deadline;
use sift_core::wire::{Damaged, Reader, Writer};

use crate::container::{Container, Imprint, Packer};
use crate::entries::COUNTS;
use crate::failure::Failure;
use crate::files::{Draft, Io};
use crate::indexed::{Indexed, IndexedWriter};
use crate::layer::HELD_AT_ONCE;
use crate::section::Grain;
use crate::sieve::{Probe, SieveSection};
use crate::sieving::Sieving;
use crate::spool::Spool;
use crate::stack::{LayerMark, Stacked};
use crate::table::{Rowed, TableWriter};

const BODY_TEXTS: &str = "texts";
const SIEVE: &str = "sieve";
const MOST_COUNTS: usize = 4;

pub(crate) struct BodyWriter<'a> {
    packer: Packer,
    texts: Spool<'a>,
    sieve: Sieving<'a>,
    last: Option<ContentHash>,
    deadline: Deadline,
}

impl<'a> BodyWriter<'a> {
    pub(crate) fn begin(
        draft: Box<dyn Draft>,
        [texts, probes]: [Spool<'a>; 2],
        deadline: Deadline,
    ) -> Result<Self, Failure> {
        let packer = Packer::begin(draft, COUNTS)?;
        Ok(Self { packer, texts, sieve: Sieving::new(probes), last: None, deadline })
    }

    pub(crate) fn sift(&mut self, hash: ContentHash) -> Result<(), Failure> {
        if self.last.replace(hash) == Some(hash) { Ok(()) } else { self.sieve.add(&hash) }
    }

    pub(crate) fn append(&mut self, packed: &[u8]) -> Result<Range<u64>, Failure> {
        let start = self.texts.written();
        self.texts.append(packed)?;
        Ok(start..self.texts.written())
    }

    pub(crate) fn count(&mut self, counts: &[u64]) -> Result<(), Failure> {
        let mut writer = Writer::default();
        for count in counts {
            writer.number(*count);
        }
        self.packer.write(&writer.finish())
    }

    pub(crate) fn pour<R: Rowed>(&mut self, table: TableWriter<'_, R>) -> Result<(), Failure> {
        table.pour(&mut self.packer, self.deadline)
    }

    pub(crate) fn pour_with_index<R: Indexed>(&mut self, table: IndexedWriter<'_, R>) -> Result<(), Failure> {
        table.pour(&mut self.packer, self.deadline)
    }

    pub(crate) fn finish(mut self) -> Result<Imprint, Failure> {
        let (packer, deadline) = (&mut self.packer, self.deadline);
        packer.section_in(BODY_TEXTS, Grain::Scattered)?;
        self.texts.pour(packer, deadline)?;
        packer.section(SIEVE)?;
        packer.write(&self.sieve.sieve(HELD_AT_ONCE, deadline)?)?;
        self.packer.finish()
    }
}

pub(crate) struct LayerBody {
    id: u64,
    rows: u64,
    counts: [u64; MOST_COUNTS],
    container: Container,
    sieve: SieveSection,
}

impl LayerBody {
    pub(crate) fn open(io: Io<'_>, path: &Path, id: u64, tables: usize) -> Result<Self, Failure> {
        let container = Container::open(io, path)?;
        let counts = counted(&container.whole(io, COUNTS)?, tables).map_err(|Damaged| container.damaged())?;
        let rows = counts.iter().try_fold(0_u64, |rows, count| rows.checked_add(*count));
        let rows = rows.ok_or_else(|| container.damaged())?;
        let sieve = SieveSection::of(&container, SIEVE)?;
        Ok(Self { id, rows, counts, container, sieve })
    }

    pub(crate) const fn mark(&self) -> LayerMark {
        LayerMark { id: self.id, rows: self.rows }
    }

    pub(crate) const fn counts(&self) -> [u64; MOST_COUNTS] {
        self.counts
    }

    pub(crate) const fn container(&self) -> &Container {
        &self.container
    }

    pub(crate) fn maybe(&self, io: Io<'_>, probe: &Probe) -> Result<bool, Failure> {
        self.sieve.maybe(io, &self.container, probe)
    }

    pub(crate) fn text(&self, io: Io<'_>, packed: Range<u64>) -> Result<Vec<u8>, Failure> {
        self.container.read(io, BODY_TEXTS, packed)
    }
}

fn counted(written: &[u8], tables: usize) -> Result<[u64; MOST_COUNTS], Damaged> {
    let (mut reader, mut counts) = (Reader::new(written), [0; MOST_COUNTS]);
    for count in counts.iter_mut().take(tables) {
        *count = reader.number()?;
    }
    if reader.is_empty() { Ok(counts) } else { Err(Damaged) }
}

pub(crate) trait Bodied: Sized {
    const COUNTS: usize;

    fn file(id: u64) -> String;

    fn within(io: Io<'_>, body: LayerBody) -> Result<Self, Failure>;

    fn body(&self) -> &LayerBody;
}

impl<L: Bodied> Stacked for L {
    fn named(id: u64) -> String {
        L::file(id)
    }

    fn read_layer(io: Io<'_>, folder: &Path, id: u64) -> Result<Self, Failure> {
        L::within(io, LayerBody::open(io, &folder.join(L::file(id)), id, L::COUNTS)?)
    }

    fn mark(&self) -> LayerMark {
        self.body().mark()
    }

    fn container(&self) -> &Container {
        self.body().container()
    }
}
