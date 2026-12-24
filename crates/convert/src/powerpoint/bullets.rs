use std::io::Read;

use super::numbers::{SLIDE_LEVELS, SlideScheme};
use crate::fault::ConvertFault;
use crate::office::xml::{Events, Namespace};

const LEVEL_OPEN: &str = "lvl";
const LEVEL_CLOSE: &str = "pPr";

#[derive(Clone)]
pub(super) enum SlideBullet {
    Absent,
    Sign,
    Counted(SlideScheme),
}

#[derive(Clone, Default)]
pub(super) struct BulletLevels {
    levels: [Option<SlideBullet>; SLIDE_LEVELS],
}

impl BulletLevels {
    pub(super) fn read<R: Read>(events: &mut Events<R>) -> Result<Self, ConvertFault> {
        let mut read = Self::default();
        while let Some(child) = events.child()? {
            let place = level(child.name()).filter(|_| child.space() == Namespace::Drawing);
            match place.and_then(|place| read.levels.get_mut(place)) {
                Some(held) => *held = read_bullet(events)?,
                None => events.skip()?,
            }
        }
        Ok(read)
    }

    pub(super) fn over(mut self, base: &Self) -> Self {
        for (own, below) in self.levels.iter_mut().zip(&base.levels) {
            if own.is_none() {
                own.clone_from(below);
            }
        }
        self
    }

    pub(super) fn at(&self, level: usize) -> Option<&SlideBullet> {
        self.levels.get(level.min(SLIDE_LEVELS.saturating_sub(1)))?.as_ref()
    }
}

fn level(name: &str) -> Option<usize> {
    let number = name.strip_prefix(LEVEL_OPEN)?.strip_suffix(LEVEL_CLOSE)?;
    number.parse().map_or(None, |number: usize| number.checked_sub(1))
}

pub(super) fn read_bullet<R: Read>(events: &mut Events<R>) -> Result<Option<SlideBullet>, ConvertFault> {
    let mut told = None;
    while let Some(child) = events.child()? {
        let bullet = match child.name() {
            "buNone" => Some(SlideBullet::Absent),
            "buChar" | "buBlip" => Some(SlideBullet::Sign),
            "buAutoNum" => Some(SlideBullet::Counted(SlideScheme::of(&child))),
            _ => None,
        };
        told = bullet.filter(|_| child.space() == Namespace::Drawing).or(told);
        events.skip()?;
    }
    Ok(told)
}
