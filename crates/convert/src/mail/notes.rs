use sift_proto::block::Piece;

use crate::blocks::noted;
use crate::codepage::UnreadSet;
use crate::fault::ConvertFault;

pub(super) const SUBJECT_LINE: &str = "subject";
pub(super) const PARTY_NAME: &str = "name of a sender or recipient";
pub(super) const PARTY_ADDRESS: &str = "address of a sender or recipient";
pub(super) const ITEM_DETAIL: &str = "place, name or address";
pub(super) const ITEM_WHOLE: &str = "times, place, name or address of this item";
pub(super) const PICTURES_SHOWN: &str = "list of the pictures that the text of this message shows";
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

    pub(super) fn kept<T: Default>(&mut self, what: &'static str, read: Result<T, ConvertFault>) -> T {
        read.unwrap_or_else(|fault| {
            if !self.told.contains(&what) {
                self.told.push(what);
                self.pieces.push(noted(&format!(
                    "The {what} cannot be read ({fault}): open the message in a mail program to read it"
                )));
            }
            T::default()
        })
    }

    pub(super) fn finish(self) -> Vec<Piece> {
        self.pieces
    }
}

pub(super) fn unread_note(what: &str, set: &UnreadSet) -> Piece {
    noted(&format!("The {what} of this message is written in {set}: open the message in a mail program to read it"))
}

pub(super) fn broken_note(fault: &ConvertFault) -> Piece {
    noted(&format!("The text of this message cannot be read ({fault}): open the message in a mail program to read it"))
}
