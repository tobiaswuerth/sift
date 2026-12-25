use std::iter;
use std::mem::take;

use crate::lines::formulas::with_dollars;

const CHART_BREAK: char = '|';
pub(super) const TABLE_START: &str = "<table";
pub(super) const TABLE_END: &str = "</table>";
const TAGGED_ROW_START: &str = "<tr";
const TAGGED_ROW_END: &str = "</tr>";
const SPANNING: &str = "span=";
const GROUPING: [&str; 4] = ["<thead>", "</thead>", "<tbody>", "</tbody>"];

struct WrittenAs {
    markup: &'static str,
    text: &'static str,
}

const READABLE: [WrittenAs; 24] = [
    WrittenAs { markup: "<br>", text: " " },
    WrittenAs { markup: "<br/>", text: " " },
    WrittenAs { markup: "<br />", text: " " },
    WrittenAs { markup: "<sup>", text: "^" },
    WrittenAs { markup: "</sup>", text: "" },
    WrittenAs { markup: "<sub>", text: "_" },
    WrittenAs { markup: "</sub>", text: "" },
    WrittenAs { markup: "<b>", text: "" },
    WrittenAs { markup: "</b>", text: "" },
    WrittenAs { markup: "<i>", text: "" },
    WrittenAs { markup: "</i>", text: "" },
    WrittenAs { markup: "<em>", text: "" },
    WrittenAs { markup: "</em>", text: "" },
    WrittenAs { markup: "<strong>", text: "" },
    WrittenAs { markup: "</strong>", text: "" },
    WrittenAs { markup: "<p>", text: "" },
    WrittenAs { markup: "</p>", text: " " },
    WrittenAs { markup: "&nbsp;", text: " " },
    WrittenAs { markup: "&dollar;", text: "$" },
    WrittenAs { markup: "&quot;", text: "\"" },
    WrittenAs { markup: "&#39;", text: "'" },
    WrittenAs { markup: "&lt;", text: "<" },
    WrittenAs { markup: "&gt;", text: ">" },
    WrittenAs { markup: "&amp;", text: "&" },
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum CellMark {
    Own,
    FromLeft,
    FromAbove,
    FromBoth,
    RowEnd,
}

struct CellWord {
    word: &'static str,
    mark: CellMark,
}

const CELL_WORDS: [CellWord; 6] = [
    CellWord { word: "<fcel>", mark: CellMark::Own },
    CellWord { word: "<ecel>", mark: CellMark::Own },
    CellWord { word: "<lcel>", mark: CellMark::FromLeft },
    CellWord { word: "<ucel>", mark: CellMark::FromAbove },
    CellWord { word: "<xcel>", mark: CellMark::FromBoth },
    CellWord { word: "<nl>", mark: CellMark::RowEnd },
];

struct MarkedCell {
    mark: CellMark,
    text: String,
}

struct TableGrid {
    rows: Vec<Vec<MarkedCell>>,
}

fn one_row(text: &str) -> String {
    with_dollars(text).split_whitespace().collect::<Vec<&str>>().join(" ")
}

fn own_cell(said: &str) -> MarkedCell {
    MarkedCell { mark: CellMark::Own, text: one_row(said) }
}

fn marked_cells(text: &str) -> Vec<MarkedCell> {
    let word = |at: usize| {
        let rest = text.get(at..)?;
        CELL_WORDS.iter().find(|known| rest.starts_with(known.word)).map(|known| (at, known))
    };
    let found: Vec<(usize, &CellWord)> = text.match_indices('<').filter_map(|(at, _)| word(at)).collect();
    let ends = found.iter().skip(1).map(|(at, _)| *at).chain([text.len()]);
    let cell = |((at, known), end): (&(usize, &CellWord), usize)| {
        let said = text.get(at.saturating_add(known.word.len())..end).unwrap_or_default();
        MarkedCell { mark: known.mark, text: one_row(said) }
    };
    let before = found.first().and_then(|(at, _)| text.get(..*at));
    let led = before.map(|said| MarkedCell { mark: CellMark::RowEnd, text: one_row(said) });
    led.into_iter().chain(found.iter().zip(ends).map(cell)).collect()
}

fn span(name: &str, further: usize) -> String {
    if further > 0 { format!(" {name}=\"{}\"", further.saturating_add(1)) } else { String::new() }
}

impl TableGrid {
    fn of(cells: Vec<MarkedCell>) -> Self {
        let mut grid = Self { rows: vec![Vec::new()] };
        for cell in cells {
            if cell.mark == CellMark::RowEnd {
                let beside = Some(own_cell(&cell.text)).filter(|beside| !beside.text.is_empty());
                grid.rows.extend([beside.into_iter().collect(), Vec::new()]);
            } else {
                grid.take(cell);
            }
        }
        grid.rows.retain(|row| !row.is_empty());
        grid
    }

    fn take(&mut self, mut cell: MarkedCell) {
        let Some((row, above)) = self.rows.split_last_mut() else { return };
        let from_left = matches!(cell.mark, CellMark::FromLeft | CellMark::FromBoth);
        let from_above = matches!(cell.mark, CellMark::FromAbove | CellMark::FromBoth);
        let from_nothing = (from_left && row.is_empty()) || (from_above && above.iter().all(Vec::is_empty));
        if from_nothing || !cell.text.is_empty() {
            cell.mark = CellMark::Own;
        }
        row.push(cell);
    }

    fn mark(&self, row: usize, column: usize) -> Option<CellMark> {
        self.rows.get(row)?.get(column).map(|cell| cell.mark)
    }

    fn merged(&self) -> bool {
        self.rows.iter().flatten().any(|cell| cell.mark != CellMark::Own)
    }

    fn piped(&self) -> String {
        let width = self.rows.iter().map(Vec::len).max().unwrap_or(0);
        let piped = |row: &Vec<MarkedCell>| {
            let said = |column: usize| row.get(column).map_or_else(String::new, |cell| cell.text.replace('|', "\\|"));
            format!("| {} |", (0..width).map(said).collect::<Vec<String>>().join(" | "))
        };
        let rule = |place: usize| (place == 0).then(|| format!("|{}", " --- |".repeat(width)));
        let lines = self.rows.iter().enumerate().flat_map(|(place, row)| iter::once(piped(row)).chain(rule(place)));
        lines.collect::<Vec<String>>().join("\n")
    }

    fn spanning(&self) -> String {
        let count = self.rows.len();
        let own = |row: usize, column: usize, cell: &MarkedCell| {
            let wide = (column.saturating_add(1)..).take_while(|at| self.mark(row, *at) == Some(CellMark::FromLeft));
            let tall =
                (row.saturating_add(1)..count).take_while(|at| self.mark(*at, column) == Some(CellMark::FromAbove));
            let spans = [span("colspan", wide.count()), span("rowspan", tall.count())].concat();
            let text = cell.text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
            format!("<td{spans}>{text}</td>")
        };
        let line = |(row, cells): (usize, &Vec<MarkedCell>)| {
            let owned = cells.iter().enumerate().filter(|(_, cell)| cell.mark == CellMark::Own);
            format!("<tr>{}</tr>\n", owned.map(|(column, cell)| own(row, column, cell)).collect::<String>())
        };
        format!("<table>\n{}</table>", self.rows.iter().enumerate().map(line).collect::<String>())
    }

    fn written(&self) -> Option<String> {
        let said = self.rows.iter().flatten().any(|cell| !cell.text.is_empty());
        let table = || if self.merged() { self.spanning() } else { self.piped() };
        (!self.rows.is_empty()).then(|| if said { table() } else { String::new() })
    }
}

pub(super) fn marked_table(text: &str) -> Option<String> {
    TableGrid::of(marked_cells(text)).written()
}

pub(super) fn charted_table(text: &str) -> Option<String> {
    let cells = |line: &str| line.split(CHART_BREAK).map(own_cell).collect::<Vec<MarkedCell>>();
    let rows = text.lines().filter(|line| !line.trim().is_empty()).map(cells).collect();
    TableGrid { rows }.written().filter(|_| text.contains(CHART_BREAK))
}

pub(super) fn readable(text: &str) -> String {
    READABLE.iter().fold(text.to_owned(), |said, written| said.replace(written.markup, written.text))
}

#[derive(Default)]
struct TaggedRows {
    rows: Vec<Vec<MarkedCell>>,
    row: Vec<MarkedCell>,
    open: Option<String>,
}

impl TaggedRows {
    fn close(&mut self) {
        if let Some(said) = self.open.take() {
            self.row.push(own_cell(&readable(&said)));
        }
    }

    fn end_row(&mut self) {
        self.rows.push(take(&mut self.row));
    }

    fn take(&mut self, piece: &str) {
        let (tag, said) = piece.split_once('>').unwrap_or((piece, ""));
        match tag {
            "tr" => {
                self.close();
                self.end_row();
            }
            "td" | "th" => {
                self.close();
                self.open = Some(said.to_owned());
            }
            "/td" | "/th" | "/tr" if piece.contains('>') => self.close(),
            _ => {
                if let Some(open) = &mut self.open {
                    open.extend(["<", piece]);
                }
            }
        }
    }
}

fn spanned_table(text: &str) -> String {
    let flat: String = text.lines().map(str::trim).collect();
    let plain = GROUPING.iter().fold(flat, |said, tag| said.replace(tag, ""));
    let whole = plain.split_inclusive(TAGGED_ROW_END).filter(|row| row.ends_with(TAGGED_ROW_END));
    let rows = whole.filter_map(|row| row.find(TAGGED_ROW_START).and_then(|at| row.get(at..)));
    let written: String = rows.flat_map(|row| [row, "\n"]).collect();
    if written.is_empty() { written } else { format!("<table>\n{written}{TABLE_END}") }
}

pub(super) fn html_table(text: &str) -> String {
    if text.contains(SPANNING) {
        return spanned_table(text);
    }
    let mut tagged = TaggedRows::default();
    text.split('<').skip(1).for_each(|piece| tagged.take(piece));
    tagged.end_row();
    tagged.rows.retain(|row| !row.is_empty());
    TableGrid { rows: tagged.rows }.written().unwrap_or_default()
}
