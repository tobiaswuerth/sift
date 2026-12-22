use sift_core::text::Kind;
use sift_proto::block::Piece;

use super::entities::plain;
use super::markup::Began;
use crate::blocks::Blocks;
use crate::fault::ConvertFault;
use crate::table::{Cell, Table, span};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Effect {
    Skip,
    Break,
    Heading(u8),
    Item,
    Code,
    Table,
    Row,
    Cell,
    Line,
    Picture,
    Title,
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
    Shaped { name: "title", effect: Effect::Title },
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
    Shaped { name: "p", effect: Effect::Break },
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
    Shaped { name: "hr", effect: Effect::Break },
    Shaped { name: "body", effect: Effect::Break },
    Shaped { name: "caption", effect: Effect::Break },
    Shaped { name: "thead", effect: Effect::Break },
    Shaped { name: "tbody", effect: Effect::Break },
    Shaped { name: "tfoot", effect: Effect::Break },
];

const VOID: &[&str] = &["img", "br", "hr", "input", "meta", "link", "source", "wbr", "area", "base", "col", "embed"];

fn effect(name: &str) -> Effect {
    KNOWN.iter().find(|known| known.name.eq_ignore_ascii_case(name)).map_or(Effect::Flows, |known| known.effect)
}

struct Unshown {
    name: String,
    depth: usize,
}

#[derive(Default)]
struct Grid {
    rows: Vec<Vec<Cell>>,
    wide: usize,
    tall: usize,
    celled: bool,
}

#[derive(Default)]
pub(super) struct Webpage {
    blocks: Blocks,
    text: String,
    gap: bool,
    kind: Option<Kind>,
    unshown: Option<Unshown>,
    titling: bool,
    title: String,
    grid: Option<Grid>,
    nested: usize,
}

impl Webpage {
    pub(super) fn say(&mut self, said: &str) {
        if self.unshown.is_some() {
            return;
        }
        let plain = plain(said);
        if self.kind == Some(Kind::Code) {
            self.text.push_str(&plain);
        } else {
            plain.chars().for_each(|letter| spell(&mut self.text, &mut self.gap, letter));
        }
    }

    pub(super) fn open(&mut self, element: &Began<'_>) -> Result<(), ConvertFault> {
        if let Some(unshown) = &mut self.unshown {
            unshown.depth = unshown.depth.saturating_add(usize::from(element.name.eq_ignore_ascii_case(&unshown.name)));
            return Ok(());
        }
        let found = effect(element.name);
        let void = VOID.iter().any(|name| element.name.eq_ignore_ascii_case(name));
        if hidden(element) && void {
            return Ok(());
        }
        if found == Effect::Skip || hidden(element) {
            self.end()?;
            self.unshown = Some(Unshown { name: element.name.to_owned(), depth: 1 });
            return Ok(());
        }
        self.shape(found, element)
    }

    fn shape(&mut self, found: Effect, element: &Began<'_>) -> Result<(), ConvertFault> {
        match found {
            Effect::Line => {
                self.gap = false;
                self.text.push('\n');
            }
            Effect::Picture => self.say(element.attribute("alt").unwrap_or_default()),
            Effect::Title => self.titling = true,
            Effect::Table | Effect::Row | Effect::Cell => self.lay(found, element)?,
            Effect::Break | Effect::Heading(_) | Effect::Item | Effect::Code => self.begin(found)?,
            Effect::Skip | Effect::Flows => {}
        }
        Ok(())
    }

    pub(super) fn close(&mut self, name: &str) -> Result<(), ConvertFault> {
        if let Some(unshown) = &mut self.unshown {
            let ends = name.eq_ignore_ascii_case(&unshown.name);
            unshown.depth = unshown.depth.saturating_sub(usize::from(ends));
            if unshown.depth == 0 {
                self.unshown = None;
            }
            return Ok(());
        }
        match effect(name) {
            Effect::Title => self.entitle(),
            Effect::Table => self.unlay(),
            Effect::Cell if self.nested == 1 => {
                self.gap = fill(self.grid.as_mut(), &mut self.text);
                Ok(())
            }
            Effect::Cell | Effect::Break | Effect::Heading(_) | Effect::Item | Effect::Code | Effect::Row => self.end(),
            Effect::Skip | Effect::Line | Effect::Picture | Effect::Flows => Ok(()),
        }
    }

    pub(super) fn finish(mut self) -> Result<Vec<Piece>, ConvertFault> {
        self.unlay()?;
        self.end()?;
        Ok(self.blocks.finish())
    }

    fn begin(&mut self, found: Effect) -> Result<(), ConvertFault> {
        self.end()?;
        self.kind = match found {
            Effect::Heading(level) => Some(Kind::Heading(level)),
            Effect::Item => Some(Kind::Item),
            Effect::Code => Some(Kind::Code),
            Effect::Skip
            | Effect::Break
            | Effect::Table
            | Effect::Row
            | Effect::Cell
            | Effect::Line
            | Effect::Picture
            | Effect::Title
            | Effect::Flows => None,
        };
        Ok(())
    }

    fn end(&mut self) -> Result<(), ConvertFault> {
        self.gap = false;
        if self.grid.as_ref().is_some_and(|grid| grid.celled) {
            if !self.text.is_empty() && !self.text.ends_with(' ') {
                self.text.push(' ');
            }
            return Ok(());
        }
        let text = std::mem::take(&mut self.text);
        let kind = self.kind.take().unwrap_or(Kind::Paragraph);
        let repeated = kind == Kind::Heading(1) && text.trim().eq_ignore_ascii_case(self.title.trim());
        if self.titling || repeated {
            return Ok(());
        }
        self.blocks.add(kind, &text).map(drop)
    }

    fn entitle(&mut self) -> Result<(), ConvertFault> {
        self.titling = false;
        let title = std::mem::take(&mut self.text).trim().to_owned();
        self.gap = false;
        self.title.clone_from(&title);
        self.blocks.add(Kind::Heading(1), &title).map(drop)
    }

    fn lay(&mut self, found: Effect, element: &Began<'_>) -> Result<(), ConvertFault> {
        if found == Effect::Table {
            self.nested = self.nested.saturating_add(1);
            if self.nested == 1 {
                self.end()?;
                self.grid = Some(Grid::default());
            }
            return Ok(());
        }
        if self.nested != 1 {
            return self.end();
        }
        self.gap = fill(self.grid.as_mut(), &mut self.text);
        let (wide, tall) = (span(element.attribute("colspan"))?, span(element.attribute("rowspan"))?);
        let Some(grid) = &mut self.grid else { return Ok(()) };
        if found == Effect::Row {
            grid.rows.push(Vec::new());
        } else {
            (grid.wide, grid.tall, grid.celled) = (wide, tall, true);
        }
        Ok(())
    }

    fn unlay(&mut self) -> Result<(), ConvertFault> {
        self.nested = self.nested.saturating_sub(1);
        if self.nested > 0 {
            return self.end();
        }
        self.gap = fill(self.grid.as_mut(), &mut self.text);
        let Some(grid) = self.grid.take() else { return Ok(()) };
        let rows: Vec<Vec<Cell>> = grid.rows.into_iter().filter(|row| !row.is_empty()).collect();
        if rows.len() < 2 || rows.iter().all(|row| row.len() < 2) {
            let mut cells = rows.into_iter().flatten();
            return cells.try_for_each(|cell| self.blocks.add(Kind::Paragraph, &cell.text).map(drop));
        }
        let mut table = Table::default();
        for row in rows {
            if let Some(cut) = table.push(row)? {
                self.blocks.add(Kind::Table, &cut)?;
            }
        }
        table.finish().map_or(Ok(()), |last| self.blocks.add(Kind::Table, &last).map(drop))
    }
}

fn spell(text: &mut String, gap: &mut bool, letter: char) {
    if letter.is_whitespace() || letter == '\u{a0}' {
        *gap = !text.is_empty() && !text.ends_with('\n');
        return;
    }
    if std::mem::take(gap) {
        text.push(' ');
    }
    text.push(letter);
}

fn fill(grid: Option<&mut Grid>, text: &mut String) -> bool {
    let Some(grid) = grid.filter(|grid| grid.celled) else { return false };
    let cell = Cell { text: std::mem::take(text).trim().to_owned(), wide: grid.wide, tall: grid.tall };
    grid.celled = false;
    match grid.rows.last_mut() {
        Some(row) => row.push(cell),
        None => grid.rows.push(vec![cell]),
    }
    false
}

fn hidden(element: &Began<'_>) -> bool {
    let styled = element.attribute("style").unwrap_or_default().to_ascii_lowercase().replace(' ', "");
    element.attribute("hidden").is_some() || styled.contains("display:none") || styled.contains("visibility:hidden")
}
