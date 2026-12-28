pub const CORNER_NUMBERS: usize = 8;

#[derive(Clone, Copy)]
pub struct PageBounds {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

impl PageBounds {
    #[must_use]
    pub const fn of_sides(sides: [f64; 4]) -> Self {
        let [left, top, right, bottom] = sides;
        Self { left, top, right, bottom }
    }

    #[must_use]
    pub fn of_corners(corners: &[f32; CORNER_NUMBERS]) -> Self {
        let along = |axis: usize| corners.iter().skip(axis).step_by(2).copied().map(f64::from);
        let least = |axis: usize| along(axis).fold(f64::MAX, f64::min);
        let most = |axis: usize| along(axis).fold(f64::MIN, f64::max);
        Self { left: least(0), top: least(1), right: most(0), bottom: most(1) }
    }

    #[must_use]
    pub fn size(&self) -> f64 {
        (self.right - self.left).max(0.0) * (self.bottom - self.top).max(0.0)
    }

    #[must_use]
    pub fn share_in(&self, other: &Self) -> f64 {
        let shared = Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        };
        shared.size() / self.size().max(1.0)
    }

    #[must_use]
    pub const fn level(&self) -> f64 {
        f64::midpoint(self.top, self.bottom)
    }

    #[must_use]
    pub fn reaches(&self, level: f64) -> bool {
        (self.top..=self.bottom).contains(&level)
    }

    #[must_use]
    pub fn apart(&self, other: &Self) -> f64 {
        let aside = (self.left - other.right).max(other.left - self.right).max(0.0);
        aside + (self.top - other.bottom).max(other.top - self.bottom).max(0.0)
    }
}
