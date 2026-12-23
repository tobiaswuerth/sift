use std::io::Read;

use crate::fault::ConvertFault;
use crate::office::xml::{Events, Namespace, Tag};

const OPEN_DESCRIPTION: &str = "desc";
const OPEN_TITLE: &str = "title";

#[derive(Default)]
pub(super) struct OpenLabel {
    title: String,
    description: String,
}

impl OpenLabel {
    pub(super) fn named(element: &Tag) -> bool {
        element.space() == Namespace::OpenPicture && [OPEN_DESCRIPTION, OPEN_TITLE].contains(&element.name())
    }

    pub(super) fn read<R: Read>(&mut self, events: &mut Events<R>, element: &Tag) -> Result<(), ConvertFault> {
        let text = events.passage()?.trim().to_owned();
        if element.name() == OPEN_TITLE {
            self.title = text;
        } else {
            self.description = text;
        }
        Ok(())
    }

    pub(super) fn told(self) -> Option<String> {
        [self.description, self.title].into_iter().find(|text| !text.is_empty())
    }
}
