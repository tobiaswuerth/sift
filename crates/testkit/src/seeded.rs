use sift_core::num::far;

pub const VOCABULARY: &[&str] = &[
    "amber", "basalt", "cedar", "delta", "ember", "fjord", "garnet", "harbor", "island", "juniper", "kelp", "lantern",
    "meadow", "nectar", "orchard", "pebble", "quartz", "river", "summit", "thicket", "umber", "valley", "willow",
    "yarrow", "zephyr", "anchor", "beacon", "canyon", "dune", "estuary",
];

pub struct Seeded(u64);

impl Seeded {
    #[must_use]
    pub fn new(fallback: u64) -> Self {
        let named = std::env::var("SIFT_SEED").unwrap_or_default();
        Self(named.parse().unwrap_or(fallback))
    }

    pub const fn draw(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    pub fn below(&mut self, bound: u64) -> u64 {
        self.draw().checked_rem(bound).unwrap_or(0)
    }

    pub fn bytes(&mut self, count: usize) -> Vec<u8> {
        (0..count).map(|_| u8::try_from(self.draw() & 0xff).unwrap_or(0)).collect()
    }

    pub fn word(&mut self) -> &'static str {
        let common = self.below(wide_len());
        let place = self.below(common.saturating_add(1));
        VOCABULARY.get(far(place)).copied().unwrap_or("amber")
    }

    pub fn words(&mut self, count: u64) -> String {
        (0..count).map(|_| self.word()).collect::<Vec<_>>().join(" ")
    }

    pub fn note(&mut self, sections: u64) -> String {
        let mut note = String::new();
        for section in 0..sections {
            let heading = format!("# {} {section}\n\n", self.word());
            note.push_str(&heading);
            for _ in 0..=self.below(3) {
                let count = self.below(40).saturating_add(1);
                note.push_str(&self.words(count));
                note.push_str(".\n\n");
            }
        }
        note
    }
}

fn wide_len() -> u64 {
    u64::try_from(VOCABULARY.len()).unwrap_or(1)
}
