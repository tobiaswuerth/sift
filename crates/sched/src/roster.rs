use std::sync::Arc;

use crate::stage::Stop;

pub(crate) trait Bulk: Send + Sync {
    fn step(&self, serving: &dyn Fn()) -> bool;

    fn bells(&self) -> &dyn Bells;
}

pub(crate) trait Bells {
    fn wake(&self);

    fn break_off(&self, stop: Stop);
}

#[derive(Clone)]
pub(crate) struct Enrolled {
    pub(crate) chain: Arc<dyn Bulk>,
    pub(crate) grip: Arc<()>,
}

pub(crate) struct Visited {
    pub(crate) number: u64,
    pub(crate) enrolled: Enrolled,
}

struct Berth {
    number: u64,
    threads: usize,
    served: u64,
    enrolled: Enrolled,
}

#[derive(Default)]
pub(crate) struct Roster {
    berths: Vec<Berth>,
    order: u64,
}

impl Roster {
    const fn following(&mut self) -> u64 {
        self.order = self.order.wrapping_add(1);
        self.order
    }

    pub(crate) fn enrol(&mut self, enrolled: Enrolled) {
        let number = self.following();
        self.berths.push(Berth { number, threads: 0, served: number, enrolled });
    }

    pub(crate) fn enter(&mut self, looked: &[u64]) -> Option<Visited> {
        let others = self.berths.iter_mut().filter(|berth| !looked.contains(&berth.number));
        let berth = others.min_by_key(|berth| (berth.threads, berth.served))?;
        berth.threads = berth.threads.saturating_add(1);
        Some(Visited { number: berth.number, enrolled: berth.enrolled.clone() })
    }

    pub(crate) fn serve(&mut self, number: u64) {
        let served = self.following();
        if let Some(berth) = self.berth(number) {
            berth.served = served;
        }
    }

    pub(crate) fn leave(&mut self, number: u64) {
        if let Some(berth) = self.berth(number) {
            berth.threads = berth.threads.saturating_sub(1);
        }
    }

    fn berth(&mut self, number: u64) -> Option<&mut Berth> {
        self.berths.iter_mut().find(|berth| berth.number == number)
    }

    pub(crate) fn dismissed(&mut self, chain: &Arc<dyn Bulk>) -> Option<Enrolled> {
        let place = self.berths.iter().position(|berth| Arc::ptr_eq(&berth.enrolled.chain, chain))?;
        Some(self.berths.remove(place).enrolled)
    }

    pub(crate) fn enrolled(&self) -> Vec<Enrolled> {
        self.berths.iter().map(|berth| berth.enrolled.clone()).collect()
    }

    pub(crate) fn dissolved(&mut self) -> Vec<Arc<dyn Bulk>> {
        self.berths.drain(..).map(|berth| berth.enrolled.chain).collect()
    }
}
