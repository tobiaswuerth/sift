use std::borrow::Cow;

struct Entity {
    name: &'static str,
    letter: char,
}

const MOST_ENTITY: usize = 10;
const ENTITIES: &[Entity] = &[
    Entity { name: "AElig", letter: 'Æ' },
    Entity { name: "Aacute", letter: 'Á' },
    Entity { name: "Agrave", letter: 'À' },
    Entity { name: "Auml", letter: 'Ä' },
    Entity { name: "Ccedil", letter: 'Ç' },
    Entity { name: "Eacute", letter: 'É' },
    Entity { name: "Egrave", letter: 'È' },
    Entity { name: "Ntilde", letter: 'Ñ' },
    Entity { name: "Oslash", letter: 'Ø' },
    Entity { name: "Ouml", letter: 'Ö' },
    Entity { name: "Uuml", letter: 'Ü' },
    Entity { name: "aacute", letter: 'á' },
    Entity { name: "acirc", letter: 'â' },
    Entity { name: "aelig", letter: 'æ' },
    Entity { name: "agrave", letter: 'à' },
    Entity { name: "amp", letter: '&' },
    Entity { name: "apos", letter: '\'' },
    Entity { name: "aring", letter: 'å' },
    Entity { name: "auml", letter: 'ä' },
    Entity { name: "bdquo", letter: '„' },
    Entity { name: "bull", letter: '•' },
    Entity { name: "ccedil", letter: 'ç' },
    Entity { name: "copy", letter: '©' },
    Entity { name: "deg", letter: '°' },
    Entity { name: "eacute", letter: 'é' },
    Entity { name: "ecirc", letter: 'ê' },
    Entity { name: "egrave", letter: 'è' },
    Entity { name: "euml", letter: 'ë' },
    Entity { name: "euro", letter: '€' },
    Entity { name: "gt", letter: '>' },
    Entity { name: "hellip", letter: '…' },
    Entity { name: "iacute", letter: 'í' },
    Entity { name: "icirc", letter: 'î' },
    Entity { name: "igrave", letter: 'ì' },
    Entity { name: "iuml", letter: 'ï' },
    Entity { name: "laquo", letter: '«' },
    Entity { name: "ldquo", letter: '“' },
    Entity { name: "lsquo", letter: '‘' },
    Entity { name: "lt", letter: '<' },
    Entity { name: "mdash", letter: '—' },
    Entity { name: "middot", letter: '·' },
    Entity { name: "nbsp", letter: ' ' },
    Entity { name: "ndash", letter: '–' },
    Entity { name: "ntilde", letter: 'ñ' },
    Entity { name: "oacute", letter: 'ó' },
    Entity { name: "ocirc", letter: 'ô' },
    Entity { name: "ograve", letter: 'ò' },
    Entity { name: "oslash", letter: 'ø' },
    Entity { name: "ouml", letter: 'ö' },
    Entity { name: "pound", letter: '£' },
    Entity { name: "quot", letter: '"' },
    Entity { name: "raquo", letter: '»' },
    Entity { name: "rdquo", letter: '”' },
    Entity { name: "reg", letter: '®' },
    Entity { name: "rsquo", letter: '’' },
    Entity { name: "sect", letter: '§' },
    Entity { name: "szlig", letter: 'ß' },
    Entity { name: "times", letter: '×' },
    Entity { name: "trade", letter: '™' },
    Entity { name: "uacute", letter: 'ú' },
    Entity { name: "ucirc", letter: 'û' },
    Entity { name: "ugrave", letter: 'ù' },
    Entity { name: "uuml", letter: 'ü' },
];

pub(super) fn plain(text: &str) -> Cow<'_, str> {
    let Some(first) = text.find('&') else { return Cow::Borrowed(text) };
    let (mut read, mut rest) = (String::with_capacity(text.len()), text);
    let mut at = Some(first);
    while let Some(place) = at {
        let (before, from) = rest.split_at(place);
        read.push_str(before);
        let after = from.get(1..).unwrap_or_default();
        if let Some(found) = named(after) {
            read.push(found.letter);
            rest = after.get(found.spent..).unwrap_or_default();
        } else {
            read.push('&');
            rest = after;
        }
        at = rest.find('&');
    }
    read.push_str(rest);
    Cow::Owned(read)
}

struct Decoded {
    letter: char,
    spent: usize,
}

fn named(after: &str) -> Option<Decoded> {
    let end = after.bytes().take(MOST_ENTITY.saturating_add(1)).position(|byte| byte == b';')?;
    let name = after.get(..end)?;
    let letter = match name.strip_prefix('#') {
        Some(number) => numbered(number)?,
        None => ENTITIES.iter().find(|entity| entity.name == name)?.letter,
    };
    Some(Decoded { letter, spent: end.saturating_add(1) })
}

fn numbered(number: &str) -> Option<char> {
    let hex = number.strip_prefix(['x', 'X']);
    let (digits, radix) = (hex.unwrap_or(number), if hex.is_some() { 16 } else { 10 });
    let mut code = 0_u32;
    for letter in digits.chars() {
        code = code.checked_mul(radix)?.checked_add(letter.to_digit(radix)?)?;
    }
    (!digits.is_empty()).then_some(code).and_then(char::from_u32).filter(|letter| *letter != '\0')
}
