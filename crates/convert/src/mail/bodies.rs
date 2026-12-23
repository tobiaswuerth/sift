use sift_proto::block::Piece;

use crate::blocks::noted;
use crate::codepage::UnreadSet;
use crate::fault::ConvertFault;
use crate::mail::notes::unread_note;

const RICH_UNREAD: &str =
    "This message holds a rich text body that cannot be read: open it in a mail program to read it";

pub(super) enum BodyForm {
    Absent,
    Wordless,
    Words(Vec<Piece>),
    Unread(UnreadSet),
    Broken(ConvertFault),
}

#[derive(Default)]
pub(super) struct BodySearch {
    wordless: bool,
    unread: Option<UnreadSet>,
    broken: Option<ConvertFault>,
}

impl BodySearch {
    pub(super) fn take(&mut self, form: BodyForm) -> Option<Vec<Piece>> {
        match form {
            BodyForm::Words(pieces) => return Some(pieces),
            BodyForm::Absent => {}
            BodyForm::Wordless => self.wordless = true,
            BodyForm::Unread(set) => self.unread = self.unread.take().or(Some(set)),
            BodyForm::Broken(fault) => self.broken = self.broken.take().or(Some(fault)),
        }
        None
    }

    pub(super) fn finish(self) -> Result<Vec<Piece>, ConvertFault> {
        match (self.unread, self.broken) {
            (Some(set), _) => Ok(vec![unread_note("text", &set)]),
            (None, Some(_)) if self.wordless => Ok(vec![noted(RICH_UNREAD)]),
            (None, Some(fault)) => Err(fault),
            (None, None) => Ok(Vec::new()),
        }
    }
}
