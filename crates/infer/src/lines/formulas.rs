struct Dress {
    opening: &'static str,
    closing: &'static str,
}

const SET_IN_TEXT: Dress = Dress { opening: "\\(", closing: "\\)" };
const SET_APART: Dress = Dress { opening: "\\[", closing: "\\]" };
const DRESSES: [Dress; 4] =
    [SET_APART, Dress { opening: "$$", closing: "$$" }, SET_IN_TEXT, Dress { opening: "$", closing: "$" }];

fn marked(text: &str, dress: &Dress, mark: &str) -> String {
    let (mut written, mut rest) = (String::with_capacity(text.len()), text);
    while let Some((before, after)) = rest.split_once(dress.opening) {
        let Some((formula, beyond)) = after.split_once(dress.closing) else { break };
        written.extend([before, mark, formula.trim(), mark]);
        rest = beyond;
    }
    written.push_str(rest);
    written
}

pub(super) fn with_dollars(text: &str) -> String {
    marked(&marked(text, &SET_IN_TEXT, "$"), &SET_APART, "$$")
}

pub(super) fn bare(formula: &str) -> String {
    let given = formula.trim();
    let inside = |dress: &Dress| given.strip_prefix(dress.opening)?.strip_suffix(dress.closing);
    let bare = DRESSES.iter().find_map(inside).unwrap_or(given);
    bare.split_whitespace().collect::<Vec<&str>>().join(" ")
}
