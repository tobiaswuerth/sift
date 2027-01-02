const TOKENS_TOGETHER: usize = 128;
const PATCHES_TOGETHER: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shapes {
    Exact,
    Laddered,
}

const fn stepped(size: usize, step: usize) -> usize {
    match size.checked_next_multiple_of(step) {
        Some(whole) => whole,
        None => size,
    }
}

const fn doubled(rows: usize) -> usize {
    match rows.checked_next_power_of_two() {
        Some(whole) => whole,
        None => rows,
    }
}

impl Shapes {
    #[must_use]
    pub const fn tokens(self, tokens: usize) -> usize {
        match self {
            Self::Exact => tokens,
            Self::Laddered => stepped(tokens, TOKENS_TOGETHER),
        }
    }

    #[must_use]
    pub const fn patches(self, patches: usize) -> usize {
        match self {
            Self::Exact => patches,
            Self::Laddered => stepped(patches, PATCHES_TOGETHER),
        }
    }

    #[must_use]
    pub const fn rows(self, rows: usize) -> usize {
        match self {
            Self::Exact => rows,
            Self::Laddered => doubled(rows),
        }
    }

    const fn part(self, rows: usize) -> usize {
        match self {
            Self::Exact => rows,
            Self::Laddered if rows.is_power_of_two() => rows,
            Self::Laddered => doubled(rows).div_euclid(2),
        }
    }

    #[must_use]
    pub fn parts(self, rows: usize, most: usize) -> Vec<usize> {
        let mut left = rows;
        let mut parts = Vec::new();
        while left > 0 {
            let part = self.part(left.min(most.max(1)));
            parts.push(part);
            left = left.saturating_sub(part);
        }
        parts
    }
}
