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

enum RelationTarget {
    Inside(Rc<str>),
    Outside(String),
}

struct Relation {
    kind: String,
    target: RelationTarget,
}

impl Relation {
    fn part(&self) -> Result<&Rc<str>, ConvertFault> {
        match &self.target {
            RelationTarget::Inside(part) => Ok(part),
            RelationTarget::Outside(target) => {
                Err(ConvertFault::Refused(format!("the file references `{target}` outside its archive")))
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Relations {
    listed: Vec<Relation>,
    numbers: BTreeMap<String, usize>,
}

impl Relations {
    pub(crate) fn part(&self, id: &str) -> Result<Option<&Rc<str>>, ConvertFault> {
        self.relation(id).map(Relation::part).transpose()
    }

    pub(crate) fn first(&self, kind: &str) -> Result<Option<&str>, ConvertFault> {
        let first = self.listed.iter().find(|relation| relation.kind == kind);
        Ok(first.map(Relation::part).transpose()?.map(AsRef::as_ref))
    }

    pub(crate) fn picture(&self, element: &Tag) -> Option<&Rc<str>> {
        let mark = PICTURE_MARKS.iter().find(|mark| element.is(mark.space, mark.element))?;
        self.held(element, mark.reference)
    }

    pub(crate) fn held(&self, element: &Tag, reference: &str) -> Option<&Rc<str>> {
        match &self.relation(element.attribute(Namespace::Link, reference)?)?.target {
            RelationTarget::Inside(part) => Some(part),
            RelationTarget::Outside(_) => None,
        }
    }

    pub(crate) fn kind(&self, id: &str) -> Option<&str> {
        self.relation(id).map(|relation| relation.kind.as_str())
    }

    fn relation(&self, id: &str) -> Option<&Relation> {
        self.numbers.get(id).and_then(|number| self.listed.get(*number))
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
        let inside = within(folder, target).map(|part| RelationTarget::Inside(part.into()));
        self.listed
            .push(Relation { kind, target: inside.unwrap_or_else(|| RelationTarget::Outside(target.to_owned())) });
        Ok(())
    }
}

pub(crate) struct OfficeFile<'a> {
    archive: Archive<'a>,
}

impl<'a> OfficeFile<'a> {
    pub(crate) fn open(input: Input<'a>) -> Result<Self, ConvertFault> {
        Archive::package(input).map(|archive| Self { archive })
    }

    pub(crate) fn closed(self) -> Archive<'a> {
        self.archive
    }

    pub(crate) fn main(&mut self) -> Result<String, ConvertFault> {
        let roots = self.read_relations(ROOT_RELATIONS, "")?;
        let main = roots.first(MAIN)?.map(str::to_owned);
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
        self.find(part)?.ok_or_else(|| unheld(part))
    }

    pub(crate) fn uncounted_part(&mut self, part: &str) -> Result<PartEvents<'_, 'a>, ConvertFault> {
        let listed = self.archive.find(part).ok_or_else(|| unheld(part))?;
        self.archive.alone(&listed).map(Events::new)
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

pub(crate) fn unheld(part: &str) -> ConvertFault {
    ConvertFault::Refused(format!("the office file names `{part}`, which it does not hold"))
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
