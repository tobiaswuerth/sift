use sift_core::page::{AREA_PARTS, PageArea};

const LINES_ACROSS: f32 = 11.0;
const EDGES_ACROSS: f32 = 48.0;
const LEAST_FRAME: f32 = 0.001;

#[derive(Clone, Copy)]
pub(crate) struct Dot {
    pub(crate) x: f32,
    pub(crate) y: f32,
}

#[derive(Clone, Copy)]
pub(crate) struct Patch {
    pub(crate) left: f32,
    pub(crate) bottom: f32,
    pub(crate) right: f32,
    pub(crate) top: f32,
}

pub(crate) struct Fit {
    pub(crate) across: f32,
    pub(crate) up: f32,
    pub(crate) right: f32,
    pub(crate) higher: f32,
}

impl Patch {
    pub(crate) const fn at(dot: Dot) -> Self {
        Self { left: dot.x, bottom: dot.y, right: dot.x, top: dot.y }
    }

    pub(crate) const fn shared(&self, other: &Self) -> Self {
        Self {
            left: self.left.max(other.left),
            bottom: self.bottom.max(other.bottom),
            right: self.right.min(other.right),
            top: self.top.min(other.top),
        }
    }

    pub(crate) const fn around(&self, other: &Self) -> Self {
        Self {
            left: self.left.min(other.left),
            bottom: self.bottom.min(other.bottom),
            right: self.right.max(other.right),
            top: self.top.max(other.top),
        }
    }

    pub(crate) fn part(&self, area: PageArea) -> Self {
        let along = |edge: u8, from: f32, size: f32| (f32::from(edge) / f32::from(AREA_PARTS)).mul_add(size, from);
        Self {
            left: along(area.left(), self.left, self.wide()),
            bottom: along(area.bottom(), self.bottom, self.high()),
            right: along(area.right(), self.left, self.wide()),
            top: along(area.top(), self.bottom, self.high()),
        }
    }

    pub(crate) const fn wide(&self) -> f32 {
        (self.right - self.left).max(0.0)
    }

    pub(crate) const fn high(&self) -> f32 {
        (self.top - self.bottom).max(0.0)
    }

    pub(crate) const fn size(&self) -> f32 {
        self.wide() * self.high()
    }

    pub(crate) const fn longer(&self) -> f32 {
        self.wide().max(self.high())
    }

    pub(crate) fn fitted(&self, place: &Self) -> Fit {
        let scale = |from: f32, to: f32| if from < LEAST_FRAME { 1.0 } else { to / from };
        let (across, up) = (scale(self.wide(), place.wide()), scale(self.high(), place.high()));
        let (right, higher) = (self.left.mul_add(-across, place.left), self.bottom.mul_add(-up, place.bottom));
        Fit { across, up, right, higher }
    }
}

pub(crate) struct Contour {
    reached: Patch,
    most: f32,
    width: f32,
    begun: Dot,
    last: Dot,
    painted: f32,
}

impl Contour {
    pub(crate) const fn line(seen: &Patch, width: f32, page: f32) -> Self {
        let beyond = width / 2.0;
        let reached = Patch {
            left: seen.left - beyond,
            bottom: seen.bottom - beyond,
            right: seen.right + beyond,
            top: seen.top + beyond,
        };
        Self { reached, width: width.max(page / LINES_ACROSS), ..Self::edge(seen, page) }
    }

    pub(crate) const fn edge(seen: &Patch, page: f32) -> Self {
        let origin = Dot { x: 0.0, y: 0.0 };
        Self {
            reached: *seen,
            most: seen.size(),
            width: page / EDGES_ACROSS,
            begun: origin,
            last: origin,
            painted: 0.0,
        }
    }

    pub(crate) const fn begin(&mut self, at: Dot) {
        self.begun = at;
        self.last = at;
    }

    pub(crate) fn draw(&mut self, to: Dot) {
        let part = Patch::at(self.last).around(&Patch::at(to)).shared(&self.reached);
        self.last = to;
        if part.left <= part.right && part.bottom <= part.top {
            self.painted += (part.wide().hypot(part.high()) * self.width).min(self.most);
        }
    }

    pub(crate) fn close(&mut self) {
        self.draw(self.begun);
    }

    pub(crate) const fn painted(&self) -> f32 {
        self.painted
    }
}
