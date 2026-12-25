use super::merges::{Area, Merges};
use super::reference::Spot;
use super::shown::{Datum, Shown};

const MOST_LABELS: usize = 8;
const MOST_LABEL_BYTES: usize = 128;
const CUT_LABEL: &str = "…";

pub(super) struct MergedLabel {
    area: Area,
    text: String,
}

#[derive(Default)]
pub(super) struct Labels {
    held: Vec<MergedLabel>,
}

impl Labels {
    pub(super) fn bytes(&self) -> usize {
        self.held.iter().fold(0, |total, label| total.saturating_add(label.text.len()))
    }

    pub(super) fn said_again(&mut self, first: &mut Shown) -> Vec<Area> {
        self.held.retain(|label| label.area.last.row >= first.row);
        for MergedLabel { area, text } in &self.held {
            let at = first.values.partition_point(|datum| datum.column < area.first.column);
            first.values.insert(at, Datum { column: area.first.column, text: text.clone() });
        }
        let row = first.row;
        self.held.iter().map(|MergedLabel { area, .. }| Area { first: Spot { row, ..area.first }, ..*area }).collect()
    }

    pub(super) fn go_on(&mut self, rows: &[Shown], merges: &Merges) {
        let Some(last) = rows.last().map(|shown| shown.row) else { return };
        let goes_on = |area: &Area| area.last.row > last;
        for shown in rows {
            let below = merges.anchored(shown.row).iter().filter(|area| goes_on(area));
            let labels = below.filter_map(|area| {
                let datum = shown.values.iter().find(|datum| datum.column == area.first.column)?;
                Some(MergedLabel { area: *area, text: shortened(&datum.text) })
            });
            self.held.extend(labels);
        }
        self.held.retain(|label| goes_on(&label.area) && !label.text.is_empty());
        self.held.sort_by_key(|label| label.area.first.column);
        self.held.truncate(MOST_LABELS);
    }
}

fn shortened(text: &str) -> String {
    if text.len() <= MOST_LABEL_BYTES {
        return text.to_owned();
    }
    let kept = text.floor_char_boundary(MOST_LABEL_BYTES.saturating_sub(CUT_LABEL.len()));
    format!("{}{CUT_LABEL}", text.get(..kept).unwrap_or_default())
}
