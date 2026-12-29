use std::collections::HashMap;
use std::sync::Arc;

use sift_core::hash::ContentHash;

use super::document_in_hand::{DocumentInHand, first_drawing, redrawing};
use super::wanted::{PictureTurn, WantedPictures};
use crate::drawing_news::PageWindow;
use crate::hold_queue::Rank;

pub(super) struct NextWindow<'h, 'r> {
    pub(super) documents: &'h mut HashMap<ContentHash, DocumentInHand<'r>>,
    pub(super) wanted: &'h mut WantedPictures<'r>,
    pub(super) ranked: Vec<Rank>,
    pub(super) room_for_pictures: bool,
}

impl NextWindow<'_, '_> {
    pub(super) fn choose(mut self) -> Option<PageWindow> {
        let (ranked, roomy) = (std::mem::take(&mut self.ranked), self.room_for_pictures);
        let contents = || ranked.iter().map(|rank| rank.content);
        let again = contents().filter(|_| roomy).find_map(|content| self.drawn_again(content));
        again.or_else(|| contents().find_map(|content| self.drawn_first(content)))
    }

    fn drawn_again(&mut self, content: ContentHash) -> Option<PageWindow> {
        let (document, wanted) = (self.documents.get(&content)?, &mut *self.wanted);
        let pages = redrawing(document, |picture| wanted.turn(picture) == Some(PictureTurn::Away));
        let asked = pages.iter().filter_map(|page| page.hash);
        asked.for_each(|picture| wanted.lay(&picture, PictureTurn::AskedFrom(content)));
        (!pages.is_empty()).then(|| PageWindow { content, stops: Arc::clone(&document.stops), pages })
    }

    fn drawn_first(&mut self, content: ContentHash) -> Option<PageWindow> {
        let document = self.documents.get_mut(&content)?;
        let pages = first_drawing(document);
        (!pages.is_empty()).then(|| PageWindow { content, stops: Arc::clone(&document.stops), pages })
    }
}
