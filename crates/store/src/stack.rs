use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;

use crate::container::Container;
use crate::failure::Failure;
use crate::files::Io;
use crate::manifest::Layered;

const LAYER_FAN: usize = 4;
const MOST_LAYERS: usize = 32;

pub(crate) struct LayerMark {
    pub(crate) id: u64,
    pub(crate) rows: u64,
}

pub(crate) trait Stacked: Sized {
    fn named(id: u64) -> String;

    fn read_layer(io: Io<'_>, folder: &Path, id: u64) -> Result<Self, Failure>;

    fn mark(&self) -> LayerMark;

    fn container(&self) -> &Container;
}

pub(crate) fn stacked<L: Stacked>(
    io: Io<'_>,
    folder: &Path,
    named: &[Layered],
    known: &[Arc<L>],
) -> Result<Vec<Arc<L>>, Failure> {
    let mut layers = Vec::new();
    for wanted in named {
        let layer = match known.iter().find(|layer| layer.mark().id == wanted.id) {
            Some(layer) => Arc::clone(layer),
            None => Arc::new(L::read_layer(io, folder, wanted.id)?),
        };
        wanted.imprint.admit(layer.container().imprint(), &folder.join(L::named(wanted.id)))?;
        layers.push(layer);
    }
    Ok(layers)
}

pub(crate) fn due<L: Stacked>(layers: &[Arc<L>]) -> Option<usize> {
    let tier = |layer: &Arc<L>| layer.mark().rows.max(1).bit_width() / 2;
    let newest: Vec<u32> = layers.iter().rev().take(LAYER_FAN).map(tier).collect();
    let alike = newest.len() == LAYER_FAN && newest.windows(2).all(|pair| pair.first() == pair.last());
    (alike || layers.len() > MOST_LAYERS).then(|| layers.len().saturating_sub(LAYER_FAN))
}

pub(crate) trait Sortable {
    type Key: Ord + Clone;

    fn key(&self) -> &Self::Key;
}

type NextBlock<'a, R> = Box<dyn FnMut() -> Result<Option<Vec<R>>, Failure> + 'a>;

pub(crate) struct Strand<'a, R> {
    queue: VecDeque<R>,
    next: NextBlock<'a, R>,
}

impl<'a, R> Strand<'a, R> {
    pub(crate) fn of(next: impl FnMut() -> Result<Option<Vec<R>>, Failure> + 'a) -> Self {
        Self { queue: VecDeque::new(), next: Box::new(next) }
    }

    fn fill(&mut self) -> Result<(), Failure> {
        while self.queue.is_empty() {
            let Some(block) = (self.next)()? else { break };
            self.queue.extend(block);
        }
        Ok(())
    }
}

pub(crate) fn merge_newest<R: Sortable>(
    mut newest_first: Vec<Strand<'_, R>>,
    visit: &mut dyn FnMut(R) -> Result<bool, Failure>,
) -> Result<(), Failure> {
    loop {
        newest_first.iter_mut().try_for_each(Strand::fill)?;
        let fronts = newest_first.iter().filter_map(|strand| strand.queue.front());
        let Some(least) = fronts.map(Sortable::key).min().cloned() else { return Ok(()) };
        let mut newest = None;
        for strand in &mut newest_first {
            if strand.queue.front().is_some_and(|row| *row.key() == least) {
                let row = strand.queue.pop_front();
                newest = newest.or(row);
            }
        }
        if let Some(row) = newest
            && !visit(row)?
        {
            return Ok(());
        }
    }
}
