const BYTE_VALUES: usize = 256;

pub(crate) struct Seeded {
    seed: String,
    drawn: u64,
}

impl Seeded {
    pub(crate) fn new(fallback: u64) -> Self {
        Self { seed: std::env::var("SIFT_SEED").unwrap_or_else(|_unset| fallback.to_string()), drawn: 0 }
    }

    pub(crate) fn below(&mut self, bound: usize) -> usize {
        self.drawn = self.drawn.saturating_add(1);
        let hash = blake3::hash(format!("{} {}", self.seed, self.drawn).as_bytes());
        let larger = |number: usize, byte: &u8| number.wrapping_mul(BYTE_VALUES).wrapping_add(usize::from(*byte));
        hash.as_bytes().iter().fold(0, |number, byte| larger(number, byte).checked_rem(bound).unwrap_or(0))
    }

    pub(crate) fn picked<'one>(&mut self, among: &[&'one str]) -> &'one str {
        among.get(self.below(among.len())).copied().unwrap_or_default()
    }
}

#[test]
fn a_seed_gives_the_same_numbers_again_and_every_number_below_the_bound() {
    let drawn = |seed: u64| {
        let mut seeded = Seeded::new(seed);
        (0..400).map(|_| seeded.below(7)).collect::<Vec<usize>>()
    };
    let numbers = drawn(3);
    assert_eq!(drawn(3), numbers);
    let kinds: std::collections::BTreeSet<usize> = numbers.into_iter().collect();
    assert_eq!(kinds.into_iter().collect::<Vec<usize>>(), [0, 1, 2, 3, 4, 5, 6]);
    assert_eq!(Seeded::new(3).below(0), 0);
    assert_eq!(Seeded::new(3).picked(&[]), "");
    assert_eq!(Seeded::new(3).picked(&["one"]), "one");
}
