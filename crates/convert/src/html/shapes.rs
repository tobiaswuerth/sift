#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Effect {
    Skip,
    Break,
    Paragraph,
    Heading(u8),
    Item,
    Code,
    Table,
    Row,
    Cell,
    Line,
    Picture,
    Raised,
    Flows,
}

struct Shaped {
    name: &'static str,
    effect: Effect,
}

const KNOWN: &[Shaped] = &[
    Shaped { name: "script", effect: Effect::Skip },
    Shaped { name: "style", effect: Effect::Skip },
    Shaped { name: "template", effect: Effect::Skip },
    Shaped { name: "noscript", effect: Effect::Skip },
    Shaped { name: "svg", effect: Effect::Skip },
    Shaped { name: "select", effect: Effect::Skip },
    Shaped { name: "datalist", effect: Effect::Skip },
    Shaped { name: "video", effect: Effect::Skip },
    Shaped { name: "audio", effect: Effect::Skip },
    Shaped { name: "canvas", effect: Effect::Skip },
    Shaped { name: "iframe", effect: Effect::Skip },
    Shaped { name: "noembed", effect: Effect::Skip },
    Shaped { name: "noframes", effect: Effect::Skip },
    Shaped { name: "h1", effect: Effect::Heading(1) },
    Shaped { name: "h2", effect: Effect::Heading(2) },
    Shaped { name: "h3", effect: Effect::Heading(3) },
    Shaped { name: "h4", effect: Effect::Heading(4) },
    Shaped { name: "h5", effect: Effect::Heading(5) },
    Shaped { name: "h6", effect: Effect::Heading(6) },
    Shaped { name: "li", effect: Effect::Item },
    Shaped { name: "dt", effect: Effect::Item },
    Shaped { name: "dd", effect: Effect::Item },
    Shaped { name: "pre", effect: Effect::Code },
    Shaped { name: "table", effect: Effect::Table },
    Shaped { name: "tr", effect: Effect::Row },
    Shaped { name: "td", effect: Effect::Cell },
    Shaped { name: "th", effect: Effect::Cell },
    Shaped { name: "br", effect: Effect::Line },
    Shaped { name: "img", effect: Effect::Picture },
    Shaped { name: "sup", effect: Effect::Raised },
    Shaped { name: "p", effect: Effect::Paragraph },
    Shaped { name: "div", effect: Effect::Break },
    Shaped { name: "section", effect: Effect::Break },
    Shaped { name: "article", effect: Effect::Break },
    Shaped { name: "header", effect: Effect::Break },
    Shaped { name: "footer", effect: Effect::Break },
    Shaped { name: "main", effect: Effect::Break },
    Shaped { name: "aside", effect: Effect::Break },
    Shaped { name: "nav", effect: Effect::Break },
    Shaped { name: "ul", effect: Effect::Break },
    Shaped { name: "ol", effect: Effect::Break },
    Shaped { name: "dl", effect: Effect::Break },
    Shaped { name: "blockquote", effect: Effect::Break },
    Shaped { name: "figure", effect: Effect::Break },
    Shaped { name: "figcaption", effect: Effect::Break },
    Shaped { name: "form", effect: Effect::Break },
    Shaped { name: "fieldset", effect: Effect::Break },
    Shaped { name: "address", effect: Effect::Break },
    Shaped { name: "center", effect: Effect::Break },
    Shaped { name: "details", effect: Effect::Break },
    Shaped { name: "summary", effect: Effect::Break },
    Shaped { name: "dialog", effect: Effect::Break },
    Shaped { name: "hgroup", effect: Effect::Break },
    Shaped { name: "menu", effect: Effect::Break },
    Shaped { name: "dir", effect: Effect::Break },
    Shaped { name: "search", effect: Effect::Break },
    Shaped { name: "legend", effect: Effect::Break },
    Shaped { name: "hr", effect: Effect::Break },
    Shaped { name: "body", effect: Effect::Break },
    Shaped { name: "caption", effect: Effect::Break },
    Shaped { name: "thead", effect: Effect::Break },
    Shaped { name: "tbody", effect: Effect::Break },
    Shaped { name: "tfoot", effect: Effect::Break },
];

const VOID: &[&str] = &["img", "br", "hr", "input", "meta", "link", "source", "wbr", "area", "base", "col", "embed"];

pub(super) fn effect(name: &str) -> Effect {
    KNOWN.iter().find(|known| known.name.eq_ignore_ascii_case(name)).map_or(Effect::Flows, |known| known.effect)
}

pub(super) fn is_void(name: &str) -> bool {
    VOID.iter().any(|void| name.eq_ignore_ascii_case(void))
}
