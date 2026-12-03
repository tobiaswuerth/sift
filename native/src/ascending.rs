pub fn partition_from<K>(sorted: &[K], from: usize, before: impl Fn(&K) -> bool) -> usize {
    let start = from.min(sorted.len());
    let (mut low, mut ahead) = (start, 0usize);
    while sorted.get(start + ahead).is_some_and(&before) {
        low = start + ahead + 1;
        ahead = 2 * ahead + 1;
    }
    let high = sorted.len().min(start + ahead);
    low + sorted[low..high].partition_point(before)
}

pub fn found_in<K: Ord>(sorted: &[K]) -> impl FnMut(&K) -> Option<usize> + '_ {
    let mut at = 0usize;
    move |each| {
        at = partition_from(sorted, at, |held| held < each);
        (sorted.get(at) == Some(each)).then_some(at)
    }
}
