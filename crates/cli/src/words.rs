use std::io::Write;

pub(crate) fn say(text: &str) {
    writeln!(std::io::stderr(), "sift: {text}").ok();
}
