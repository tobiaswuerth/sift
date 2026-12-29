use std::collections::{BTreeMap, BTreeSet};

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::page::{PageArea, PageToRead, PageView, ReadingCause};
use sift_store::catalog::{Entry, Stamp, State};
use sift_store::hold_changes::HoldChanges;
use sift_store::holds::{DrawnAs, DrawnBy, HeldPages, HeldPath, ListedPage, NewHold, PagesDrawn, recounted};
use sift_store::manifest::{Conversion, Manifest};
use sift_store::records::{PageKey, ReadBy};
use sift_store::totals::PageSum;
use sift_testkit::held::{HELD_AT, hold, to_draw};
use sift_testkit::seeded::Seeded;

use crate::layering::{Tested, content};
use crate::rack::{HeldRows, Rack, entered, failed, picture, scan};

fn pages_listed(rows: &HeldRows) -> PageSum {
    let pages = rows.documents.values().map(|hold| hold.pages.listed.len()).sum();
    PageSum { documents: wide(rows.paths.len()), pages: wide(pages) }
}

fn random_page(seeded: &mut Seeded, page: u32) -> Vec<ListedPage> {
    let small = |number: u64| u32::try_from(number).unwrap_or(0);
    let mut pages = Vec::new();
    for part in 0..=small(seeded.below(3)) {
        let area = PageArea::new(3, 9, 64, 100).filter(|_| part > 0).unwrap_or(PageArea::WHOLE);
        let cause = if part == 0 { ReadingCause::Garbled } else { ReadingCause::Figure };
        let view = PageView { page, part, area };
        let drawn = match seeded.below(6) {
            0 => DrawnAs::Nothing { reason: "läßt sich nicht zeichnen".to_owned() },
            _ => DrawnAs::Picture { hash: picture(seeded.below(40)) },
        };
        pages
            .push(ListedPage { page: PageToRead { view, cause, above: small(seeded.below(900)) }, drawn: Some(drawn) });
    }
    pages
}

fn random_hold(seeded: &mut Seeded, version: ContentHash) -> NewHold {
    let mut held = hold(version, &[]);
    held.document.converter = Conversion { name: seeded.word().to_owned(), version: seeded.draw() };
    held.pages = random_pages(seeded);
    let length = usize::try_from(seeded.below(20_000)).unwrap_or(0);
    let held = NewHold { converted: seeded.bytes(length), ..held };
    if seeded.below(2) == 0 { to_draw(held) } else { held }
}

fn random_pages(seeded: &mut Seeded) -> HeldPages {
    let by = ReadBy { readers: picture(seeded.draw()), longest: u16::try_from(seeded.below(1 << 16)).unwrap_or(0) };
    let last = u32::try_from(seeded.below(30)).unwrap_or(0);
    let listed = (1..=last).flat_map(|page| random_page(seeded, page)).collect();
    HeldPages { drawn: Some(DrawnBy { drawing: seeded.draw(), by }), listed }
}

fn drawn_further(seeded: &mut Seeded, held: &NewHold) -> PagesDrawn {
    let by = ReadBy { readers: picture(seeded.draw()), longest: 1540 };
    let anew = DrawnBy { drawing: seeded.draw(), by };
    let drawn = held.pages.drawn.filter(|_| seeded.below(3) > 0).unwrap_or(anew);
    let share = seeded.below(4);
    let mut listed = BTreeMap::new();
    for page in &held.pages.listed {
        if share == 0 || seeded.below(4) < share {
            let shown = Some(DrawnAs::Picture { hash: picture(seeded.below(40)) });
            let key = PageKey::of(held.document.content, &page.page.view);
            listed.insert(key, ListedPage { page: page.page, drawn: shown });
        }
    }
    let (document, pages) = (held.document.clone(), wide(held.pages.listed.len()));
    PagesDrawn { document, drawn, pages, all: share == 0, listed }
}

fn after(held: &HeldPages, content: ContentHash, step: &PagesDrawn) -> HeldPages {
    let same = held.drawn.is_some_and(|drawn| drawn.draws_like(&step.drawn));
    let page = |known: &ListedPage| {
        let drawn = known.drawn.clone().filter(|_| same);
        let earlier = ListedPage { drawn, ..known.clone() };
        step.listed.get(&PageKey::of(content, &known.page.view)).cloned().unwrap_or(earlier)
    };
    HeldPages { drawn: Some(step.drawn), listed: held.listed.iter().map(page).collect() }
}

#[derive(Default)]
struct World {
    held: HeldRows,
    entered: BTreeMap<String, ContentHash>,
    fresh: BTreeSet<ContentHash>,
}

#[derive(Default)]
struct WorldTurn {
    changes: HoldChanges,
    documents: Vec<NewHold>,
    rows: Vec<Entry>,
}

impl World {
    fn hold(&mut self, seeded: &mut Seeded, path: &str, turn: &mut WorldTurn) {
        let version = content(seeded.below(12));
        let unfolds = (seeded.below(3) == 0).then(|| Conversion { name: seeded.word().to_owned(), version: 2 });
        let held = HeldPath {
            path: path.to_owned(),
            stamp: Stamp { size: seeded.draw(), changed: 7 },
            content: version,
            unfolds,
        };
        if seeded.below(4) == 0 || !self.held.documents.contains_key(&version) {
            let fresh = random_hold(seeded, version);
            turn.documents.retain(|earlier| earlier.document.content != version);
            turn.documents.push(fresh.clone());
            self.held.documents.insert(version, fresh);
            self.fresh.insert(version);
        }
        self.draw(seeded, &version, &mut turn.changes);
        turn.changes.hold_path(held.clone());
        self.held.paths.insert(path.to_owned(), held);
    }

    fn draw(&mut self, seeded: &mut Seeded, version: &ContentHash, changes: &mut HoldChanges) {
        let known = !self.fresh.contains(version);
        let stands = known && self.held.paths.values().any(|held| held.content == *version);
        let Some(held) = self.held.documents.get_mut(version).filter(|_| stands && seeded.below(2) == 0) else {
            return;
        };
        let step = drawn_further(seeded, held);
        held.pages = after(&held.pages, *version, &step);
        changes.draw(step);
    }

    fn settle(&mut self, seeded: &mut Seeded, path: &str) -> Entry {
        self.held.paths.remove(path);
        let version = content(seeded.below(12));
        let state = match seeded.below(4) {
            0 => State::Gone,
            1 => failed(),
            _ => entered(HELD_AT, version),
        };
        self.entered.remove(path);
        self.entered.extend(state.content().map(|entering| (path.to_owned(), *entering)));
        Entry { path: path.to_owned(), state }
    }

    fn turn(&mut self, seeded: &mut Seeded) -> WorldTurn {
        let mut turn = WorldTurn::default();
        self.fresh.clear();
        let touched: BTreeSet<u64> = (0..seeded.below(6)).map(|_| seeded.below(25)).collect();
        for path in touched.into_iter().map(scan) {
            match seeded.below(4) {
                0..=1 => self.hold(seeded, &path, &mut turn),
                2 => turn.rows.push(self.settle(seeded, &path)),
                _ => turn.rows.extend(
                    self.entered
                        .get(&path)
                        .map(|version| Entry { path: path.clone(), state: entered(Stamp::UNSETTLED, *version) }),
                ),
            }
        }
        let still: BTreeSet<ContentHash> = self.held.paths.values().map(|held| held.content).collect();
        self.held.documents.retain(|version, _| still.contains(version));
        turn
    }
}

fn assert_any_order_gives_the_rows_of_a_plain_map(seed: u64) -> Tested {
    let (mut seeded, mut rack, mut world) = (Seeded::new(seed), Rack::new(), World::default());
    for step in 0..50 {
        let due = rack.holds()?.due();
        if let Some(from) = due.or_else(|| (seeded.below(6) == 0).then_some(rack.manifest.holds.len() / 2)) {
            rack.fold(from)?;
        } else {
            let WorldTurn { mut changes, documents, rows } = world.turn(&mut seeded);
            if !documents.is_empty() {
                changes.adopt(rack.write(&documents)?);
            }
            rack.enter(&changes, &rows)?;
        }
        assert_eq!(rack.rows()?, world.held, "step {step}");
        let (io, holds) = (rack.shelf.io(), rack.holds()?);
        assert_eq!(rack.manifest.listed, pages_listed(&world.held), "step {step}");
        let mut walked = Manifest::default();
        recounted(io, holds.clone())?.note(&mut walked);
        let kept = Manifest { holds: rack.manifest.holds.clone(), listed: rack.manifest.listed, ..Manifest::default() };
        assert_eq!(walked, kept, "step {step}: what a walk counts");
        for path in (0..26).map(scan).filter(|path| !world.held.paths.contains_key(path)) {
            assert_eq!(holds.get(io, &path)?, None, "step {step}: {path}");
        }
        for version in (0..13).map(content).filter(|version| !world.held.documents.contains_key(version)) {
            assert_eq!((holds.document(io, &version)?, holds.pages(io, &version)?), (None, None), "step {step}");
        }
    }
    Ok(())
}

#[test]
fn any_order_of_holds_rows_and_folds_gives_the_held_documents_of_a_plain_map() -> Tested {
    assert_any_order_gives_the_rows_of_a_plain_map(733)
}

#[test]
fn another_order_of_holds_rows_and_folds_gives_the_held_documents_of_a_plain_map_too() -> Tested {
    assert_any_order_gives_the_rows_of_a_plain_map(734)
}
