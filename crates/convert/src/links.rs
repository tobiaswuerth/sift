use std::collections::BTreeMap;

use crate::archive::Archive;
use crate::fault::ConvertFault;
use crate::xml::{Event, Events};

pub(crate) const SLIDE_SUFFIX: &str = "/slide";
pub(crate) const NOTES_SUFFIX: &str = "/notesSlide";
const PRESENTATION: &str = "ppt/presentation.xml";
const PRESENTATION_RELS: &str = "ppt/_rels/presentation.xml.rels";
const MOST_SLIDES: usize = 1 << 12;
const MOST_REFS: usize = 1 << 12;

pub(crate) fn slide_ids(archive: &mut Archive<'_>) -> Result<Vec<String>, ConvertFault> {
    let Some(entry) = archive.entry(PRESENTATION)? else {
        return Err(ConvertFault::Refused("the PowerPoint file does not hold ppt/presentation.xml".to_owned()));
    };
    let mut events = Events::new(entry);
    let mut ids = Vec::new();
    while let Some(event) = events.next()? {
        let (Event::Start(element) | Event::Empty(element)) = event else { continue };
        if element.name() != "p:sldId" {
            continue;
        }
        let Some(id) = element.attribute("r:id").filter(|id| !id.is_empty()) else {
            return Err(ConvertFault::Refused("the deck names a slide without a reference".to_owned()));
        };
        if ids.len() >= MOST_SLIDES {
            return Err(too_many_slides());
        }
        ids.push(id.to_owned());
    }
    Ok(ids)
}

pub(crate) fn presentation_rels(archive: &mut Archive<'_>) -> Result<BTreeMap<String, String>, ConvertFault> {
    relationships(archive, PRESENTATION_RELS, SLIDE_SUFFIX)
}

pub(crate) fn relationships(
    archive: &mut Archive<'_>,
    path: &str,
    suffix: &str,
) -> Result<BTreeMap<String, String>, ConvertFault> {
    let Some(entry) = archive.entry(path)? else { return Ok(BTreeMap::new()) };
    let mut events = Events::new(entry);
    let mut found = BTreeMap::new();
    while let Some(event) = events.next()? {
        let (Event::Start(element) | Event::Empty(element)) = event else { continue };
        if element.name() != "Relationship" {
            continue;
        }
        let kind = element.attribute("Type").unwrap_or_default();
        if !kind.ends_with(suffix) {
            continue;
        }
        let id = element.attribute("Id").unwrap_or_default();
        let target = element.attribute("Target").unwrap_or_default();
        if id.is_empty() || target.is_empty() {
            continue;
        }
        if found.len() >= MOST_REFS {
            return Err(ConvertFault::Refused("the file names more references than the converter reads".to_owned()));
        }
        if found.insert(id.to_owned(), target.to_owned()).is_some() {
            return Err(ConvertFault::Refused(format!("the file names the reference `{id}` twice")));
        }
    }
    Ok(found)
}

pub(crate) fn related(path: &str) -> String {
    let (directory, file) = path.rsplit_once('/').unwrap_or(("", path));
    format!("{directory}/_rels/{file}.rels")
}

pub(crate) fn folder(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(directory, _)| directory)
}

fn too_many_slides() -> ConvertFault {
    ConvertFault::Refused(format!("the deck holds more than {MOST_SLIDES} slides"))
}
