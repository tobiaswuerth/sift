use std::fmt::Write;

pub(crate) fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for letter in text.chars() {
        match letter {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other if other.is_control() => {
                write!(out, "\\u{:04x}", u32::from(other)).unwrap_or_default();
            }
            other => out.push(other),
        }
    }
    out.push('"');
    out
}
