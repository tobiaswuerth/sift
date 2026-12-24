use std::io::{BufReader, ErrorKind, Read};

use quick_xml::XmlVersion;
use quick_xml::events::{BytesRef, BytesStart, Event as Raw};
use quick_xml::name::{NamespaceResolver, ResolveResult};
use quick_xml::reader::NsReader;

use super::metered::{Metered, pass_text};
use crate::blocks::{grown, too_much_text};
use crate::fault::ConvertFault;

const MOST_XML_DEPTH: usize = 256;
const MOST_ATTRIBUTES: usize = 256;
const OFF: [&str; 3] = ["0", "false", "off"];
const ON: [&str; 3] = ["1", "true", "on"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Namespace {
    Word,
    WordDrawing,
    Drawing,
    Deck,
    Sheet,
    Link,
    Relationships,
    Compatibility,
    OpenOffice,
    OpenText,
    OpenTable,
    OpenDrawing,
    OpenDeck,
    OpenStyle,
    OpenPicture,
    OpenLink,
    OldDrawing,
    NewSymbols,
    Other,
    Unbound,
}

struct Schema {
    uri: &'static str,
    space: Namespace,
}

const SCHEMAS: &[Schema] = &[
    Schema { uri: "http://schemas.openxmlformats.org/wordprocessingml/2006/main", space: Namespace::Word },
    Schema { uri: "http://purl.oclc.org/ooxml/wordprocessingml/main", space: Namespace::Word },
    Schema {
        uri: "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing",
        space: Namespace::WordDrawing,
    },
    Schema { uri: "http://purl.oclc.org/ooxml/drawingml/wordprocessingDrawing", space: Namespace::WordDrawing },
    Schema { uri: "http://schemas.openxmlformats.org/drawingml/2006/main", space: Namespace::Drawing },
    Schema { uri: "http://purl.oclc.org/ooxml/drawingml/main", space: Namespace::Drawing },
    Schema { uri: "http://schemas.openxmlformats.org/presentationml/2006/main", space: Namespace::Deck },
    Schema { uri: "http://purl.oclc.org/ooxml/presentationml/main", space: Namespace::Deck },
    Schema { uri: "http://schemas.openxmlformats.org/spreadsheetml/2006/main", space: Namespace::Sheet },
    Schema { uri: "http://purl.oclc.org/ooxml/spreadsheetml/main", space: Namespace::Sheet },
    Schema { uri: "http://schemas.openxmlformats.org/officeDocument/2006/relationships", space: Namespace::Link },
    Schema { uri: "http://purl.oclc.org/ooxml/officeDocument/relationships", space: Namespace::Link },
    Schema { uri: "http://schemas.openxmlformats.org/package/2006/relationships", space: Namespace::Relationships },
    Schema { uri: "http://schemas.openxmlformats.org/markup-compatibility/2006", space: Namespace::Compatibility },
    Schema { uri: "urn:oasis:names:tc:opendocument:xmlns:office:1.0", space: Namespace::OpenOffice },
    Schema { uri: "urn:oasis:names:tc:opendocument:xmlns:text:1.0", space: Namespace::OpenText },
    Schema { uri: "urn:oasis:names:tc:opendocument:xmlns:table:1.0", space: Namespace::OpenTable },
    Schema { uri: "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0", space: Namespace::OpenDrawing },
    Schema { uri: "urn:oasis:names:tc:opendocument:xmlns:presentation:1.0", space: Namespace::OpenDeck },
    Schema { uri: "urn:oasis:names:tc:opendocument:xmlns:style:1.0", space: Namespace::OpenStyle },
    Schema { uri: "urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0", space: Namespace::OpenPicture },
    Schema { uri: "http://www.w3.org/1999/xlink", space: Namespace::OpenLink },
    Schema { uri: "urn:schemas-microsoft-com:vml", space: Namespace::OldDrawing },
    Schema { uri: "http://schemas.microsoft.com/office/word/2015/wordml/symex", space: Namespace::NewSymbols },
];

fn space_of(resolved: &ResolveResult<'_>) -> Namespace {
    match resolved {
        ResolveResult::Unbound => Namespace::Unbound,
        ResolveResult::Unknown(_) => Namespace::Other,
        ResolveResult::Bound(namespace) => {
            SCHEMAS.iter().find(|schema| schema.uri == namespace.0).map_or(Namespace::Other, |schema| schema.space)
        }
    }
}

struct Property {
    space: Namespace,
    name: String,
    value: String,
}

pub(crate) struct Tag {
    space: Namespace,
    name: String,
    attributes: Vec<Property>,
}

impl Tag {
    pub(crate) fn is(&self, space: Namespace, name: &str) -> bool {
        self.space == space && self.name == name
    }

    pub(crate) const fn space(&self) -> Namespace {
        self.space
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn attribute(&self, space: Namespace, name: &str) -> Option<&str> {
        let named = |attribute: &&Property| attribute.space == space && attribute.name == name;
        self.attributes.iter().find(named).map(|attribute| attribute.value.as_str())
    }

    pub(crate) fn on(&self, space: Namespace, name: &str) -> bool {
        self.attribute(space, name).is_none_or(|value| !OFF.contains(&value.trim().to_ascii_lowercase().as_str()))
    }

    pub(crate) fn flagged(&self, space: Namespace, name: &str) -> bool {
        self.attribute(space, name).is_some_and(|value| ON.contains(&value.trim().to_ascii_lowercase().as_str()))
    }
}

pub(crate) enum Event {
    Start(Tag),
    End,
    Text(String),
}

#[derive(Clone, Copy)]
enum TypeLine {
    Refused,
    PassedOver,
}

impl TypeLine {
    fn pass(self) -> Result<(), ConvertFault> {
        let refused = "the XML declares a document type with entities, which office files do not hold";
        match self {
            Self::Refused => Err(ConvertFault::Refused(refused.to_owned())),
            Self::PassedOver => Ok(()),
        }
    }
}

pub(crate) struct Events<R> {
    reader: NsReader<BufReader<Metered<R>>>,
    buffer: Vec<u8>,
    depth: usize,
    kept: usize,
    closing: bool,
    ended: bool,
    type_line: TypeLine,
}

impl<R: Read> Events<R> {
    pub(crate) fn new(input: R) -> Self {
        let mut reader = NsReader::from_reader(BufReader::new(Metered::new(input)));
        reader.config_mut().check_end_names = true;
        Self {
            reader,
            buffer: Vec::new(),
            depth: 0,
            kept: 0,
            closing: false,
            ended: false,
            type_line: TypeLine::Refused,
        }
    }

    pub(crate) fn of_any_type(input: R) -> Self {
        Self { type_line: TypeLine::PassedOver, ..Self::new(input) }
    }

    pub(crate) fn root(&mut self) -> Result<Tag, ConvertFault> {
        loop {
            match self.read()? {
                Some(Event::Start(element)) => return Ok(element),
                Some(Event::End | Event::Text(_)) => {}
                None => return Err(ConvertFault::Refused("the XML holds no element".to_owned())),
            }
        }
    }

    pub(crate) fn next(&mut self) -> Result<Event, ConvertFault> {
        self.read()?.ok_or_else(|| ConvertFault::Refused("the XML ends inside an element".to_owned()))
    }

    pub(crate) fn child(&mut self) -> Result<Option<Tag>, ConvertFault> {
        loop {
            match self.next()? {
                Event::Start(element) => return Ok(Some(element)),
                Event::End => return Ok(None),
                Event::Text(_) => {}
            }
        }
    }

    pub(crate) fn skip(&mut self) -> Result<(), ConvertFault> {
        let mut open = 1_usize;
        while open > 0 {
            if !self.closing {
                pass_text(self.reader.get_mut()).map_err(unreadable)?;
            }
            match self.next()? {
                Event::Start(_) => open = open.saturating_add(1),
                Event::End => open = open.saturating_sub(1),
                Event::Text(_) => {}
            }
        }
        Ok(())
    }

    pub(crate) fn tolerate(
        &mut self,
        read: impl FnOnce(&mut Self) -> Result<(), ConvertFault>,
    ) -> Result<Option<ConvertFault>, ConvertFault> {
        let depth = self.depth;
        let Err(fault) = read(self) else { return Ok(None) };
        let mut broken = self.ended;
        while !broken && self.depth >= depth {
            broken = self.next().is_err() && self.ended;
        }
        if broken { Err(fault) } else { Ok(Some(fault)) }
    }

    pub(crate) fn text(&mut self) -> Result<String, ConvertFault> {
        let mut text = String::new();
        loop {
            match self.next()? {
                Event::Start(_) => self.skip()?,
                Event::End => return Ok(text),
                Event::Text(part) => {
                    grown(text.len(), part.len())?;
                    text.push_str(&part);
                }
            }
        }
    }

    pub(crate) fn passage(&mut self) -> Result<String, ConvertFault> {
        let text = self.text()?;
        self.kept = grown(self.kept, text.len())?;
        Ok(text)
    }

    fn read(&mut self) -> Result<Option<Event>, ConvertFault> {
        if self.closing {
            self.closing = false;
            return Ok(Some(Event::End));
        }
        self.buffer.clear();
        self.reader.get_mut().get_mut().renew();
        let read = self.reader.read_resolved_event_into(&mut self.buffer);
        self.ended = !read.as_ref().is_ok_and(|read| !matches!(read.1, Raw::Eof));
        let (resolved, raw) = read.map_err(broken_off)?;
        let space = space_of(&resolved);
        let event = match raw {
            Raw::Start(start) => {
                self.depth = self.depth.saturating_add(1);
                within(self.depth)?;
                Event::Start(element(space, &start, self.reader.resolver())?)
            }
            Raw::Empty(start) => {
                within(self.depth.saturating_add(1))?;
                self.closing = true;
                Event::Start(element(space, &start, self.reader.resolver())?)
            }
            Raw::End(_) => {
                self.depth = self.depth.saturating_sub(1);
                Event::End
            }
            Raw::Text(text) => Event::Text(text.xml10_content().into_owned()),
            Raw::CData(data) => Event::Text(data.into_inner().into_owned()),
            Raw::GeneralRef(reference) => Event::Text(reference_value(&reference)?),
            Raw::DocType(_) => self.type_line.pass().map(|()| Event::Text(String::new()))?,
            Raw::Comment(_) | Raw::Decl(_) | Raw::PI(_) => Event::Text(String::new()),
            Raw::Eof => return Ok(None),
        };
        Ok(Some(event))
    }
}

fn within(depth: usize) -> Result<(), ConvertFault> {
    if depth > MOST_XML_DEPTH {
        return Err(ConvertFault::Refused(format!("the XML nests deeper than {MOST_XML_DEPTH} elements")));
    }
    Ok(())
}

fn element(space: Namespace, start: &BytesStart<'_>, resolver: &NamespaceResolver) -> Result<Tag, ConvertFault> {
    let name = start.local_name().into_inner().to_owned();
    let mut attributes = Vec::new();
    for listed in start.attributes() {
        let listed = listed.map_err(unreadable)?;
        if attributes.len() >= MOST_ATTRIBUTES {
            return Err(ConvertFault::Refused(
                "the XML holds more attributes on an element than the reader allows".to_owned(),
            ));
        }
        let (bound, local) = resolver.resolve_attribute(listed.key);
        let value = listed.normalized_value(XmlVersion::Implicit1_0).map_err(unreadable)?.into_owned();
        attributes.push(Property { space: space_of(&bound), name: local.into_inner().to_owned(), value });
    }
    Ok(Tag { space, name, attributes })
}

fn reference_value(reference: &BytesRef<'_>) -> Result<String, ConvertFault> {
    let resolved = reference.resolve_char_ref().map_err(unreadable)?;
    if let Some(letter) = resolved {
        return Ok(letter.to_string());
    }
    match reference.as_ref() {
        "amp" => Ok("&".to_owned()),
        "lt" => Ok("<".to_owned()),
        "gt" => Ok(">".to_owned()),
        "quot" => Ok("\"".to_owned()),
        "apos" => Ok("'".to_owned()),
        other => {
            Err(ConvertFault::Refused(format!("the XML names an entity `{other}` that office files do not define")))
        }
    }
}

fn broken_off(error: quick_xml::Error) -> ConvertFault {
    let overlong = matches!(&error, quick_xml::Error::Io(cause) if cause.kind() == ErrorKind::FileTooLarge);
    if overlong { too_much_text() } else { unreadable(error) }
}

fn unreadable(error: impl std::fmt::Display) -> ConvertFault {
    ConvertFault::Refused(format!("the XML cannot be read: {error}"))
}
