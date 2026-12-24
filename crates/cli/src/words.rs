use std::io::Write;

const fn shown(sign: char) -> char {
    if sign.is_control() && !matches!(sign, '\n' | '\t') { char::REPLACEMENT_CHARACTER } else { sign }
}

pub(crate) fn say(text: &str) {
    let text: String = text.replace("\r\n", "\n").chars().map(shown).collect();
    writeln!(std::io::stderr(), "sift: {text}").ok();
}
