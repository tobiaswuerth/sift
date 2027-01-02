use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};

pub const MOST_SHAPES_MET: usize = 1 << 12;

pub trait StandsAside: Send + Sync {
    fn aside(&self);
    fn back(&self);
}

#[derive(Clone, Default)]
pub struct AsideTold {
    to: Arc<OnceLock<Arc<dyn StandsAside>>>,
}

impl AsideTold {
    pub fn attend(&self, to: &Arc<dyn StandsAside>) {
        self.to.get_or_init(|| Arc::clone(to));
    }
}

pub struct ShapesMet {
    met: BTreeSet<Vec<i64>>,
    told: AsideTold,
}

impl ShapesMet {
    #[must_use]
    pub const fn new(told: AsideTold) -> Self {
        Self { met: BTreeSet::new(), told }
    }

    pub fn run<T, E>(&mut self, shape: Vec<i64>, call: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
        if self.met.contains(&shape) {
            return call();
        }
        let told = self.told.to.get();
        if let Some(to) = told {
            to.aside();
        }
        let made = call();
        if let Some(to) = told {
            to.back();
        }
        if made.is_ok() {
            if self.met.len() >= MOST_SHAPES_MET {
                self.met.clear();
            }
            self.met.insert(shape);
        }
        made
    }
}
