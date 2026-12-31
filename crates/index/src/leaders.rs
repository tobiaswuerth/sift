use std::collections::BinaryHeap;

pub(crate) struct Leaders<T> {
    held: BinaryHeap<T>,
    most: usize,
}

impl<T: Ord> Leaders<T> {
    pub(crate) const fn of(most: usize) -> Self {
        Self { held: BinaryHeap::new(), most }
    }

    pub(crate) fn offer(&mut self, offered: T) -> bool {
        if self.held.len() < self.most {
            self.held.push(offered);
            return true;
        }
        let Some(mut last) = self.held.peek_mut().filter(|last| offered < **last) else { return false };
        *last = offered;
        true
    }

    pub(crate) fn last(&self) -> Option<&T> {
        self.held.peek().filter(|_| self.held.len() >= self.most)
    }

    pub(crate) fn in_order(self) -> Vec<T> {
        self.held.into_sorted_vec()
    }
}
