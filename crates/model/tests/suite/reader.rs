use std::error::Error;

pub(crate) type Tested = Result<(), Box<dyn Error>>;

const CONTINUE: u8 = 0x80;
const PAYLOAD: u8 = 0x7f;
const LONGEST_VARINT: u32 = 10;
const WIRE_BITS: u32 = 3;
const WIRE_MASK: u64 = 0b111;
const WIRE_VARINT: u64 = 0;
const WIRE_LENGTH: u64 = 2;
const WIRE_FIXED32: u64 = 5;
const VARINT_SHIFT: u32 = 7;
const FIXED32_WIDTH: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Content {
    Varint(u64),
    Bytes(Vec<u8>),
    Fixed32(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Field {
    pub number: u64,
    pub content: Content,
}

pub(crate) fn varint(rest: &mut &[u8]) -> Result<u64, Box<dyn Error>> {
    let mut value = 0_u64;
    for index in 0..LONGEST_VARINT {
        let (&byte, tail) = rest.split_first().ok_or("the varint is cut off")?;
        *rest = tail;
        let shift = index.checked_mul(VARINT_SHIFT).ok_or("overflow")?;
        value |= u64::from(byte & PAYLOAD).checked_shl(shift).ok_or("the varint is too long")?;
        if byte & CONTINUE == 0 {
            return Ok(value);
        }
    }
    Err("the varint is too long".into())
}

fn taken<'a>(rest: &mut &'a [u8], count: usize) -> Result<&'a [u8], Box<dyn Error>> {
    let (head, tail) = rest.split_at_checked(count).ok_or("the field is cut off")?;
    *rest = tail;
    Ok(head)
}

pub(crate) fn fields(bytes: &[u8]) -> Result<Vec<Field>, Box<dyn Error>> {
    let mut rest = bytes;
    let mut found = Vec::new();
    while !rest.is_empty() {
        let key = varint(&mut rest)?;
        let number = key.checked_shr(WIRE_BITS).ok_or("overflow")?;
        let content = match key & WIRE_MASK {
            WIRE_VARINT => Content::Varint(varint(&mut rest)?),
            WIRE_LENGTH => {
                let length = usize::try_from(varint(&mut rest)?)?;
                Content::Bytes(taken(&mut rest, length)?.to_vec())
            }
            WIRE_FIXED32 => Content::Fixed32(u32::from_le_bytes(taken(&mut rest, FIXED32_WIDTH)?.try_into()?)),
            other => return Err(format!("wire type {other} is not used").into()),
        };
        found.push(Field { number, content });
    }
    Ok(found)
}

pub(crate) fn numbered(bytes: &[u8], number: u64) -> Result<Vec<Content>, Box<dyn Error>> {
    Ok(fields(bytes)?.into_iter().filter(|field| field.number == number).map(|field| field.content).collect())
}

pub(crate) fn sole(bytes: &[u8], number: u64) -> Result<Content, Box<dyn Error>> {
    let mut all = numbered(bytes, number)?;
    match (all.pop(), all.is_empty()) {
        (Some(only), true) => Ok(only),
        _ => Err(format!("field {number} does not occur exactly once").into()),
    }
}

pub(crate) fn text(bytes: &[u8], number: u64) -> Result<String, Box<dyn Error>> {
    match sole(bytes, number)? {
        Content::Bytes(raw) => Ok(String::from_utf8(raw)?),
        Content::Varint(_) | Content::Fixed32(_) => Err(format!("field {number} is not text").into()),
    }
}

pub(crate) fn inner(bytes: &[u8], number: u64) -> Result<Vec<u8>, Box<dyn Error>> {
    match sole(bytes, number)? {
        Content::Bytes(raw) => Ok(raw),
        Content::Varint(_) | Content::Fixed32(_) => Err(format!("field {number} is not a message").into()),
    }
}

pub(crate) fn unsigned(bytes: &[u8], number: u64) -> Result<u64, Box<dyn Error>> {
    match sole(bytes, number)? {
        Content::Varint(value) => Ok(value),
        Content::Bytes(_) | Content::Fixed32(_) => Err(format!("field {number} is not a varint").into()),
    }
}

pub(crate) fn messages(bytes: &[u8], number: u64) -> Result<Vec<Vec<u8>>, Box<dyn Error>> {
    numbered(bytes, number)?
        .into_iter()
        .map(|content| match content {
            Content::Bytes(raw) => Ok(raw),
            Content::Varint(_) | Content::Fixed32(_) => Err(format!("field {number} is not a message").into()),
        })
        .collect()
}
