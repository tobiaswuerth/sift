use std::collections::{HashMap, VecDeque};

use sift_core::hash::ContentHash;
use sift_proto::page::Picture;
use sift_store::records::PageKey;

use crate::picture_room::PictureRoom;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PictureTurn {
    Away,
    AskedFrom(ContentHash),
    Drawn,
    AtModel,
    Doubted,
}

struct WantedPicture {
    turn: PictureTurn,
    shown: Vec<PageKey>,
}

pub(super) struct DrawnPicture {
    pub(super) hash: ContentHash,
    pub(super) picture: Picture,
}

pub(super) struct WantedPictures<'a> {
    room: &'a PictureRoom,
    wanted: HashMap<ContentHash, WantedPicture>,
    drawn: VecDeque<DrawnPicture>,
}

impl<'a> WantedPictures<'a> {
    pub(super) fn on(room: &'a PictureRoom) -> Self {
        Self { room, wanted: HashMap::new(), drawn: VecDeque::new() }
    }

    pub(super) fn want(&mut self, hash: ContentHash, page: PageKey) {
        let away = || WantedPicture { turn: PictureTurn::Away, shown: Vec::new() };
        self.wanted.entry(hash).or_insert_with(away).shown.push(page);
    }

    pub(super) fn turn(&self, hash: &ContentHash) -> Option<PictureTurn> {
        self.wanted.get(hash).map(|wanted| wanted.turn)
    }

    pub(super) fn lay(&mut self, hash: &ContentHash, turn: PictureTurn) {
        self.wanted.entry(*hash).and_modify(|wanted| wanted.turn = turn);
    }

    pub(super) fn arrive(&mut self, hash: ContentHash, picture: Option<Picture>) {
        let open = matches!(self.turn(&hash), Some(PictureTurn::Away | PictureTurn::AskedFrom(_)));
        if !open {
            return self.room.forgo(picture.as_ref());
        }
        self.lay(&hash, if picture.is_some() { PictureTurn::Drawn } else { PictureTurn::Away });
        self.drawn.extend(picture.map(|picture| DrawnPicture { hash, picture }));
    }

    pub(super) fn next(&mut self) -> Option<DrawnPicture> {
        while let Some(drawn) = self.drawn.pop_front() {
            self.room.forgo(Some(&drawn.picture));
            if self.turn(&drawn.hash) == Some(PictureTurn::Drawn) {
                self.lay(&drawn.hash, PictureTurn::AtModel);
                return Some(drawn);
            }
        }
        None
    }

    pub(super) fn finish(&mut self, hash: &ContentHash) -> Vec<PageKey> {
        self.wanted.remove(hash).map_or_else(Vec::new, |wanted| wanted.shown)
    }

    pub(super) fn leave(&mut self, hash: &ContentHash, content: &ContentHash) -> Vec<PageKey> {
        let Some(wanted) = self.wanted.get_mut(hash) else { return Vec::new() };
        let left = wanted.shown.extract_if(.., |page| page.content == *content).collect();
        if wanted.shown.is_empty() {
            self.wanted.remove(hash);
        } else if wanted.turn == PictureTurn::AskedFrom(*content) {
            wanted.turn = PictureTurn::Away;
        }
        left
    }

    pub(super) fn only_doubted(&self) -> bool {
        !self.wanted.is_empty() && self.wanted.values().all(|wanted| wanted.turn == PictureTurn::Doubted)
    }
}

pub(super) fn pictures_of(wanted: &WantedPictures<'_>, content: &ContentHash) -> Vec<ContentHash> {
    let shows = |one: &WantedPicture| one.shown.iter().any(|page| page.content == *content);
    wanted.wanted.iter().filter(|(_, one)| shows(one)).map(|(hash, _)| *hash).collect()
}

pub(super) fn none_drawn(wanted: &WantedPictures<'_>) -> bool {
    wanted.drawn.is_empty()
}
