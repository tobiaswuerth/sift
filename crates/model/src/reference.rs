use sift_core::num::{at, far, thin};

use crate::formula::{MOST_TOKENS, MOST_WIDTH};
use crate::unfit::Unfit;

pub(crate) const REFERENCE_FILE: &str = "reference.bin";

pub(crate) const MOST_REFERENCE_BYTES: u64 = 16 << 20;
const REFERENCE_MAGIC: [u8; 4] = *b"SREF";
const REFERENCE_FORMAT: u32 = 1;
const MOST_CASES: usize = 256;
const WORD: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub struct Case {
    pub ids: Vec<u32>,
    pub output: Vec<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reference {
    width: u32,
    cases: Vec<Case>,
}

struct Scanner<'a> {
    rest: &'a [u8],
}

impl Scanner<'_> {
    fn word(&mut self) -> Result<[u8; WORD], Unfit> {
        let (word, rest) = self.rest.split_first_chunk::<WORD>().ok_or_else(|| refuse("is cut off"))?;
        self.rest = rest;
        Ok(*word)
    }

    fn unsigned(&mut self) -> Result<u32, Unfit> {
        Ok(u32::from_le_bytes(self.word()?))
    }

    fn real(&mut self) -> Result<f32, Unfit> {
        Ok(f32::from_le_bytes(self.word()?))
    }
}

fn refuse(reason: impl Into<String>) -> Unfit {
    Unfit::part(REFERENCE_FILE, reason)
}

impl Reference {
    pub fn new(width: u32, cases: Vec<Case>) -> Result<Self, Unfit> {
        within_width(width)?;
        within_cases(cases.len())?;
        for case in &cases {
            within_ids(case.ids.len())?;
            if case.output.len() != at(width) {
                return Err(refuse(format!(
                    "holds a case of {} values, where the width needs {width} values",
                    case.output.len()
                )));
            }
            if case.output.iter().any(|value| !value.is_finite()) {
                return Err(refuse("holds a value that is not finite"));
            }
        }
        Ok(Self { width, cases })
    }

    pub fn read(bytes: &[u8]) -> Result<Self, Unfit> {
        let mut cursor = Scanner { rest: bytes };
        if cursor.word()? != REFERENCE_MAGIC {
            return Err(refuse("does not begin with the magic word of a reference"));
        }
        let format = cursor.unsigned()?;
        if format != REFERENCE_FORMAT {
            return Err(refuse(format!("is of format {format}, but only format {REFERENCE_FORMAT} can be read")));
        }
        let count = at(cursor.unsigned()?);
        within_cases(count)?;
        let width = cursor.unsigned()?;
        within_width(width)?;
        let cases = (0..count).map(|_| case(&mut cursor, width)).collect::<Result<Vec<_>, _>>()?;
        if !cursor.rest.is_empty() {
            return Err(refuse(format!("holds {} bytes after its last case", cursor.rest.len())));
        }
        Self::new(width, cases)
    }

    #[must_use]
    pub fn bytes(&self) -> Vec<u8> {
        let mut bytes = REFERENCE_MAGIC.to_vec();
        bytes.extend(REFERENCE_FORMAT.to_le_bytes());
        bytes.extend(thin(self.cases.len()).to_le_bytes());
        bytes.extend(self.width.to_le_bytes());
        for case in &self.cases {
            bytes.extend(thin(case.ids.len()).to_le_bytes());
            bytes.extend(case.ids.iter().flat_map(|id| id.to_le_bytes()));
            bytes.extend(case.output.iter().flat_map(|value| value.to_le_bytes()));
        }
        bytes
    }

    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    #[must_use]
    pub fn cases(&self) -> &[Case] {
        &self.cases
    }
}

fn within_width(width: u32) -> Result<(), Unfit> {
    if (1..=MOST_WIDTH).contains(&u64::from(width)) {
        return Ok(());
    }
    Err(refuse(format!("has a width of {width}, which must lie between 1 and {MOST_WIDTH}")))
}

fn within_cases(count: usize) -> Result<(), Unfit> {
    if count == 0 {
        return Err(refuse("holds no cases"));
    }
    if count > MOST_CASES {
        return Err(refuse(format!("holds {count} cases, more than the {MOST_CASES} allowed")));
    }
    Ok(())
}

fn within_ids(count: usize) -> Result<(), Unfit> {
    if (1..=far(MOST_TOKENS)).contains(&count) {
        return Ok(());
    }
    Err(refuse(format!("holds a case of {count} token ids, which must lie between 1 and {MOST_TOKENS}")))
}

fn case(cursor: &mut Scanner<'_>, width: u32) -> Result<Case, Unfit> {
    let length = at(cursor.unsigned()?);
    within_ids(length)?;
    let ids = (0..length).map(|_| cursor.unsigned()).collect::<Result<Vec<_>, _>>()?;
    let output = (0..width).map(|_| cursor.real()).collect::<Result<Vec<_>, _>>()?;
    Ok(Case { ids, output })
}
