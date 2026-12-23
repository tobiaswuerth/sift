use std::io::Read;

use sift_core::text::Kind;

use crate::fault::ConvertFault;
use crate::office::illustrations::is_picture;
use crate::office::xml::{Events, Namespace, Tag};

const OPEN_DESCRIPTION: &str = "desc";
const OPEN_TITLE: &str = "title";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum OpenSaid {
    Words(Kind),
    Picture,
    Shown,
}

pub(super) struct OpenAside {
    pub(super) said: OpenSaid,
    pub(super) text: String,
}

#[derive(Default)]
pub(super) struct OpenLabel {
    title: String,
    description: String,
    shown: Option<String>,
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

    pub(super) fn notice(&mut self, element: &Tag) {
        let reference = element.attribute(Namespace::OpenLink, "href");
        let named = reference.filter(|path| element.is(Namespace::OpenDrawing, "image") && is_picture(path));
        self.shown = self.shown.take().or_else(|| named.map(str::to_owned));
    }

    pub(super) fn asides(self) -> Vec<OpenAside> {
        let told = [self.description, self.title].into_iter().find(|text| !text.is_empty());
        let told = told.map(|text| OpenAside { said: OpenSaid::Picture, text });
        told.into_iter().chain(self.shown.map(|text| OpenAside { said: OpenSaid::Shown, text })).collect()
    }
}
