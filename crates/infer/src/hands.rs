use sift_sched::pool::{Alongside, alongside};

use crate::session::Breakdown;

#[must_use]
pub fn work_groups(count: usize, hands: usize) -> Vec<usize> {
    let groups = hands.clamp(1, count.max(1));
    let (each, over) = (count.div_euclid(groups), count.rem_euclid(groups));
    let sizes = (0..groups).map(|group| each.saturating_add(usize::from(group < over)));
    sizes.filter(|size| *size > 0).collect()
}

#[must_use]
pub fn hands_for(count: usize, least_each: usize, hands: usize) -> usize {
    hands.min(count.div_ceil(least_each.max(1))).max(1)
}

pub fn by_hands<T: Sync, R: Send>(
    name: &str,
    items: &[T],
    hands: usize,
    work: impl Fn(usize, &[T]) -> Vec<R> + Sync,
) -> Result<Vec<R>, Breakdown> {
    let (mut left, mut first, work) = (items, 0_usize, &work);
    let mut groups = work_groups(items.len(), hands).into_iter().map(|size| {
        let (group, rest) = left.split_at(size.min(left.len()));
        let start = first;
        (left, first) = (rest, first.saturating_add(group.len()));
        move || work(start, group)
    });
    let own = groups.next();
    let Alongside { jobs, main } =
        alongside(name, groups.collect(), |_refused| own.map_or_else(Vec::new, |group| group()));
    let mut made = main;
    for group in jobs {
        made.extend(group.map_err(Breakdown::Unprepared)?);
    }
    Ok(made)
}
