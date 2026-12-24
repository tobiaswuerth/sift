use std::collections::BTreeSet;

use sift_proto::block::Piece;

use super::package::within;
use crate::archive::Archive;

pub(crate) const PICTURE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "tif", "tiff", "bmp"];
const MOST_ILLUSTRATIONS: usize = 4095;

#[derive(Default)]
pub(crate) struct Illustrations {
    parts: BTreeSet<String>,
}

impl Illustrations {
    pub(crate) fn show(&mut self, path: &str) {
        if is_picture(path) {
            self.enclose(path);
        }
    }

    pub(crate) fn enclose(&mut self, path: &str) {
        let named = within("", path).filter(|_| self.parts.len() < MOST_ILLUSTRATIONS);
        self.parts.extend(named.map(|part| part.to_ascii_lowercase()));
    }

    pub(crate) fn parts(&self) -> impl Iterator<Item = &str> {
        self.parts.iter().map(String::as_str)
    }
}

pub(crate) struct Illustrated<'a> {
    pub(crate) blocks: Vec<Piece>,
    pub(crate) pictures: Illustrations,
    pub(crate) package: Option<Archive<'a>>,
}

pub(crate) fn is_picture(path: &str) -> bool {
    let known = |extension: &str| PICTURE_EXTENSIONS.iter().any(|known| known.eq_ignore_ascii_case(extension));
    path.rsplit_once('.').is_some_and(|(_, extension)| known(extension))
}
