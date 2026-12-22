const MOST_RTF_WORD: usize = 32;
const MOST_RTF_FIGURES: usize = 10;
const RTF_HEX: u32 = 16;
const RTF_DECIMAL: i32 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RtfToken<'a> {
    Open,
    Close,
    Word(RtfControl<'a>),
    Symbol(u8),
    Byte(u8),
    Text(&'a [u8]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RtfControl<'a> {
    pub(super) name: &'a str,
    pub(super) number: Option<i32>,
}

pub(super) struct RtfTokens<'a> {
    rest: &'a [u8],
}

impl<'a> RtfTokens<'a> {
    pub(super) const fn new(bytes: &'a [u8]) -> Self {
        Self { rest: bytes }
    }

    pub(super) fn next(&mut self) -> Option<RtfToken<'a>> {
        loop {
            let (first, after) = self.rest.split_first()?;
            if plain(*first) {
                return Some(RtfToken::Text(self.taken(plain)));
            }
            self.rest = after;
            let found = match first {
                b'{' => Some(RtfToken::Open),
                b'}' => Some(RtfToken::Close),
                b'\\' => self.controlled(),
                _ => None,
            };
            if found.is_some() {
                return found;
            }
        }
    }

    pub(super) fn pass(&mut self, count: usize) {
        self.rest = self.rest.get(count..).unwrap_or_default();
    }

    fn taken(&mut self, fits: impl Fn(u8) -> bool) -> &'a [u8] {
        let end = self.rest.iter().position(|byte| !fits(*byte)).unwrap_or(self.rest.len());
        let (found, rest) = self.rest.split_at_checked(end).unwrap_or((self.rest, &[]));
        self.rest = rest;
        found
    }

    fn controlled(&mut self) -> Option<RtfToken<'a>> {
        let (first, after) = self.rest.split_first()?;
        if first.is_ascii_alphabetic() {
            return Some(RtfToken::Word(self.worded()));
        }
        self.rest = after;
        if *first != b'\'' {
            return Some(RtfToken::Symbol(*first));
        }
        let (pair, rest) = self.rest.split_first_chunk::<2>()?;
        let [high, low] = pair.map(|digit| char::from(digit).to_digit(RTF_HEX));
        let byte = high?.checked_mul(RTF_HEX)?.checked_add(low?)?;
        self.rest = rest;
        Some(RtfToken::Byte(u8::try_from(byte).unwrap_or(u8::MAX)))
    }

    fn worded(&mut self) -> RtfControl<'a> {
        let letters = self.taken(|byte| byte.is_ascii_alphabetic());
        let name = str::from_utf8(letters.get(..MOST_RTF_WORD).unwrap_or(letters)).unwrap_or_default();
        let signed = self.rest.first() == Some(&b'-');
        let figures = self.rest.get(usize::from(signed)..).unwrap_or_default();
        let count = figures.iter().take(MOST_RTF_FIGURES).take_while(|byte| byte.is_ascii_digit()).count();
        let read = figures.iter().take(count).try_fold(0_i32, |value, digit| {
            value.checked_mul(RTF_DECIMAL)?.checked_add(i32::from(digit.checked_sub(b'0')?))
        });
        let number = read.filter(|_| count > 0).map(|value| if signed { value.saturating_neg() } else { value });
        if count > 0 {
            self.pass(count.saturating_add(usize::from(signed)));
        }
        if self.rest.first() == Some(&b' ') {
            self.pass(1);
        }
        RtfControl { name, number }
    }
}

const fn plain(byte: u8) -> bool {
    !matches!(byte, b'{' | b'}' | b'\\' | b'\r' | b'\n' | 0)
}
