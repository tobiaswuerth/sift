use std::io::{BufReader, Read};

use quick_xml::XmlVersion;
use quick_xml::events::{BytesRef, BytesStart, Event as Raw};
use quick_xml::reader::Reader;

use crate::fault::ConvertFault;

const MOST_XML_DEPTH: usize = 256;
const MOST_ATTRIBUTES: usize = 64;

struct Named {
    name: String,
    value: String,
}

pub(crate) struct XmlElement {
    name: String,
    attributes: Vec<Named>,
}

impl XmlElement {
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|named| named.name == name).map(|named| named.value.as_str())
    }
}

pub(crate) enum Event {
    Start(XmlElement),
    Empty(XmlElement),
    End(String),
    Text(String),
}

pub(crate) struct Events<R> {
    reader: Reader<BufReader<R>>,
    buffer: Vec<u8>,
    depth: usize,
}

impl<R: Read> Events<R> {
    pub(crate) fn new(input: R) -> Self {
        let mut reader = Reader::from_reader(BufReader::new(input));
        reader.config_mut().check_end_names = true;
        Self { reader, buffer: Vec::new(), depth: 0 }
    }

    pub(crate) fn next(&mut self) -> Result<Option<Event>, ConvertFault> {
        loop {
            self.buffer.clear();
            let raw = self.reader.read_event_into(&mut self.buffer).map_err(unreadable)?;
            match raw {
                Raw::Start(start) => {
                    self.depth =
                        self.depth.checked_add(1).filter(|depth| *depth <= MOST_XML_DEPTH).ok_or_else(too_deep)?;
                    return Ok(Some(Event::Start(element(&start)?)));
                }
                Raw::Empty(start) => return Ok(Some(Event::Empty(element(&start)?))),
                Raw::End(end) => {
                    self.depth = self.depth.saturating_sub(1);
                    return Ok(Some(Event::End(end.name().as_ref().to_owned())));
                }
                Raw::Text(text) => return Ok(Some(Event::Text(text.xml10_content().into_owned()))),
                Raw::CData(data) => return Ok(Some(Event::Text(data.into_inner().into_owned()))),
                Raw::GeneralRef(reference) => return Ok(Some(Event::Text(reference_value(&reference)?))),
                Raw::DocType(_) => {
                    return Err(ConvertFault::Refused(
                        "the XML declares a document type with entities, which office files do not hold".to_owned(),
                    ));
                }
                Raw::Comment(_) | Raw::Decl(_) | Raw::PI(_) => {}
                Raw::Eof => return Ok(None),
            }
        }
    }
}

fn element(start: &BytesStart<'_>) -> Result<XmlElement, ConvertFault> {
    let name = start.name().as_ref().to_owned();
    let mut attributes = Vec::new();
    for listed in start.attributes() {
        let listed = listed.map_err(unreadable)?;
        if attributes.len() >= MOST_ATTRIBUTES {
            return Err(ConvertFault::Refused(
                "the XML holds more attributes on an element than the reader allows".to_owned(),
            ));
        }
        let value = listed.normalized_value(XmlVersion::Implicit1_0).map_err(unreadable)?.into_owned();
        attributes.push(Named { name: listed.key.as_ref().to_owned(), value });
    }
    Ok(XmlElement { name, attributes })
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

fn unreadable(error: impl std::fmt::Display) -> ConvertFault {
    ConvertFault::Refused(format!("the XML cannot be read: {error}"))
}

fn too_deep() -> ConvertFault {
    ConvertFault::Refused(format!("the XML nests deeper than {MOST_XML_DEPTH} elements"))
}
