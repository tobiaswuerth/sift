use std::collections::BTreeMap;
use std::rc::Rc;

use crate::archive::{Archive, ArchiveEntry};
use crate::fault::ConvertFault;
use crate::input::Input;
use crate::office::xml::{Events, Namespace, Tag};

const ROOT_RELATIONS: &str = "_rels/.rels";
const MAIN: &str = "officeDocument";
const OUTSIDE: &str = "external";
const MOST_RELATIONS: usize = 1 << 16;
const MOST_PATH_BYTES: usize = 512;

pub(crate) type PartEvents<'b, 'a> = Events<ArchiveEntry<'b, 'a>>;

struct PictureMark {
    space: Namespace,
    element: &'static str,
    reference: &'static str,
}

const PICTURE_MARKS: [PictureMark; 2] = [
    PictureMark { space: Namespace::Drawing, element: "blip", reference: "embed" },
    PictureMark { space: Namespace::OldDrawing, element: "imagedata", reference: "id" },
];

struct Relation {
    kind: String,
    part: Rc<str>,
}

#[derive(Default)]
pub(crate) struct Relations {
    listed: Vec<Relation>,
    numbers: BTreeMap<String, usize>,
}

impl Relations {
    pub(crate) fn part(&self, id: &str) -> Option<&Rc<str>> {
        self.relation(id).map(|relation| &relation.part)
    }

    pub(crate) fn picture(&self, element: &Tag) -> Option<&Rc<str>> {
        let mark = PICTURE_MARKS.iter().find(|mark| element.is(mark.space, mark.element))?;
        self.part(element.attribute(Namespace::Link, mark.reference)?)
    }

    pub(crate) fn kind(&self, id: &str) -> Option<&str> {
        self.relation(id).map(|relation| relation.kind.as_str())
    }

    fn relation(&self, id: &str) -> Option<&Relation> {
        self.numbers.get(id).and_then(|number| self.listed.get(*number))
    }

    pub(crate) fn parts<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = &'a str> {
        self.listed.iter().filter(move |relation| relation.kind == kind).map(|relation| relation.part.as_ref())
    }

    fn add(&mut self, element: &Tag, folder: &str) -> Result<(), ConvertFault> {
        let named = |name: &str| element.attribute(Namespace::Unbound, name).unwrap_or_default();
        let (id, kind, target) = (named("Id"), named("Type"), named("Target"));
        if named("TargetMode").eq_ignore_ascii_case(OUTSIDE) || id.is_empty() || target.is_empty() {
            return Ok(());
        }
        if self.listed.len() >= MOST_RELATIONS {
            return Err(ConvertFault::Refused("the file names more references than the converter reads".to_owned()));
        }
        let kind = kind.rsplit('/').next().unwrap_or_default().to_owned();
        if self.numbers.insert(id.to_owned(), self.listed.len()).is_some() {
            return Err(ConvertFault::Refused(format!("the file names the reference `{id}` twice")));
        }
        self.listed.push(Relation { kind, part: resolved(folder, target)?.into() });
        Ok(())
    }
}

pub(crate) struct OfficeFile<'a> {
    archive: Archive<'a>,
}

impl<'a> OfficeFile<'a> {
    pub(crate) fn open(input: Input<'a>) -> Result<Self, ConvertFault> {
        Archive::open(input).map(|archive| Self { archive })
    }

    pub(crate) fn closed(self) -> Archive<'a> {
        self.archive
    }

    pub(crate) fn main(&mut self) -> Result<String, ConvertFault> {
        let roots = self.read_relations(ROOT_RELATIONS, "")?;
        let main = roots.parts(MAIN).next().map(str::to_owned);
        main.ok_or_else(|| ConvertFault::Refused("the office file does not name its main part".to_owned()))
    }

    pub(crate) fn relations(&mut self, part: &str) -> Result<Relations, ConvertFault> {
        let (folder, file) = part.rsplit_once('/').unwrap_or(("", part));
        let separator = if folder.is_empty() { "" } else { "/" };
        self.read_relations(&format!("{folder}{separator}_rels/{file}.rels"), folder)
    }

    pub(crate) fn find(&mut self, part: &str) -> Result<Option<PartEvents<'_, 'a>>, ConvertFault> {
        Ok(self.archive.entry(part)?.map(Events::new))
    }

    pub(crate) fn part(&mut self, part: &str) -> Result<PartEvents<'_, 'a>, ConvertFault> {
        let missing = || ConvertFault::Refused(format!("the office file names `{part}`, which it does not hold"));
        self.find(part)?.ok_or_else(missing)
    }

    fn read_relations(&mut self, path: &str, folder: &str) -> Result<Relations, ConvertFault> {
        let mut relations = Relations::default();
        let Some(mut events) = self.find(path)? else { return Ok(relations) };
        events.root()?;
        while let Some(element) = events.child()? {
            if element.is(Namespace::Relationships, "Relationship") {
                relations.add(&element, folder)?;
            }
            events.skip()?;
        }
        Ok(relations)
    }
}

fn resolved(folder: &str, target: &str) -> Result<String, ConvertFault> {
    let outside = || ConvertFault::Refused(format!("the file references `{target}` outside its archive"));
    within(folder, target).ok_or_else(outside)
}

pub(crate) fn within(folder: &str, target: &str) -> Option<String> {
    if target.contains(['\\', ':', '\0']) {
        return None;
    }
    let (base, path) = target.strip_prefix('/').map_or((folder, target), |rooted| ("", rooted));
    let mut parts: Vec<&str> = base.split('/').filter(|part| !part.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    let joined = parts.join("/");
    (!joined.is_empty() && joined.len() <= MOST_PATH_BYTES).then_some(joined)
}
