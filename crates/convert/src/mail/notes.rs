use sift_proto::block::Piece;

use crate::blocks::noted;
use crate::codepage::UnreadSet;

pub(super) const SUBJECT_LINE: &str = "subject";
pub(super) const PARTY_NAME: &str = "name of a sender or recipient";
pub(super) const PARTY_ADDRESS: &str = "address of a sender or recipient";
pub(super) const ITEM_DETAIL: &str = "place, name or address";
pub(super) const FILE_NAME: &str = "name of an attachment";

#[derive(Default)]
pub(super) struct MailNotes {
    told: Vec<&'static str>,
    pieces: Vec<Piece>,
}

impl MailNotes {
    pub(super) fn tell(&mut self, what: &'static str, set: &UnreadSet) {
        if !self.told.contains(&what) {
            self.told.push(what);
            self.pieces.push(unread_note(what, set));
        }
    }

    pub(super) fn legible(&mut self, what: &'static str, read: Result<String, UnreadSet>) -> String {
        read.unwrap_or_else(|set| {
            self.tell(what, &set);
            String::new()
        })
    }

    pub(super) fn finish(self) -> Vec<Piece> {
        self.pieces
    }
}

pub(super) fn unread_note(what: &str, set: &UnreadSet) -> Piece {
    noted(&format!("The {what} of this message is written in {set}: open the message in a mail program to read it"))
}
