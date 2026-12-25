use sift_infer::lines::detected::{DetectorMaps, TextLine, text_lines};
use sift_infer::lines::grey::GreyPage;
use sift_infer::lines::sheet::{DetectorSheet, Print};
use sift_infer::lines::strips::{LineStrip, STRIP_HEIGHT, line_strips, strips_ink};
use sift_testkit::seeded::Seeded;

use crate::Tested;
use crate::line_pages::{plan, toned};

const PAGE_HEIGHT: usize = 1000;
const PAGE_WIDTH: usize = 200;

struct Stroke {
    rows: std::ops::Range<usize>,
    columns: std::ops::Range<usize>,
    tone: u8,
}

fn ruled(strokes: &[Stroke]) -> GreyPage {
    toned(PAGE_HEIGHT, PAGE_WIDTH, |row, column| {
        let held = strokes.iter().find(|stroke| stroke.rows.contains(&row) && stroke.columns.contains(&column));
        held.map_or(255, |stroke| stroke.tone)
    })
}

fn pieces(page: &GreyPage, print: Print) -> Vec<[f64; 2]> {
    let (rows, columns) = (page.height().div_euclid(2), page.width().div_euclid(2));
    let printed = |row: usize| if row == rows.div_euclid(5).saturating_mul(2) { 5.0 } else { -5.0 };
    let seg: Vec<f32> = (0..rows).flat_map(|row| vec![printed(row); columns]).collect();
    let sheet = DetectorSheet::laid(page, plan(page.height(), page.width(), print));
    let maps = DetectorMaps { seg: &seg, dist: &[1.0_f32].repeat(seg.len().saturating_mul(2)) };
    text_lines(page, &sheet, &maps).iter().map(|line| line.bounds).map(|[left, _, right, _]| [left, right]).collect()
}

const fn rule(columns: std::ops::Range<usize>, tone: u8) -> Stroke {
    Stroke { rows: 300..500, columns, tone }
}

#[test]
fn a_printed_rule_between_columns_cuts_the_lines_of_a_dense_page() {
    let whole = vec![[0.0, 200.0]];
    let page = ruled(&[rule(100..102, 0)]);
    assert_eq!(pieces(&page, Print::Dense), [[0.0, 98.6], [103.4, 200.0]]);
    assert_eq!(pieces(&page, Print::Usual), whole);
    let cut = |stroke: Stroke| pieces(&ruled(&[stroke]), Print::Dense) != whole;
    assert_eq!([242, 243].map(|tone| cut(rule(100..102, tone))), [true, false]);
    assert_eq!([243, 244].map(|tone| cut(rule(100..101, tone))), [true, false]);
    assert_eq!([cut(rule(100..112, 0)), cut(rule(100..113, 0))], [true, false]);
    assert_eq!([15..17, 16..18].map(|columns| cut(rule(columns, 0))), [false, true]);
    assert_eq!([182..184, 183..185].map(|columns| cut(rule(columns, 0))), [true, false]);
    let long = |rows| cut(Stroke { rows, columns: 100..102, tone: 0 });
    assert_eq!([long(350..429), long(350..430)], [false, true]);
    assert_eq!([long(0..410), long(396..1000)], [true, true]);
    assert_eq!([long(280..397), long(280..398), long(404..600), long(405..600)], [true, true, true, true]);
    assert_eq!([long(280..395), long(408..600)], [false, false]);
}

#[test]
fn a_rule_is_followed_where_it_steps_aside_and_a_short_page_has_shorter_rules() {
    let stepping =
        [Stroke { rows: 260..400, columns: 100..101, tone: 0 }, Stroke { rows: 400..540, columns: 101..102, tone: 0 }];
    assert_eq!(pieces(&ruled(&stepping), Print::Dense).len(), 2);
    let short = |length: usize| {
        let rows = 20..length.saturating_add(20);
        let page = toned(100, 80, |row, column| if column == 40 && rows.contains(&row) { 0 } else { 255 });
        pieces(&page, Print::Dense).len()
    };
    assert_eq!([short(59), short(60)], [1, 2]);
}

fn sloping() -> GreyPage {
    toned(120, 120, |row, column| u8::try_from(row.saturating_add(column)).unwrap_or(0))
}

const fn level([left, top, right, bottom]: [f64; 4]) -> TextLine {
    TextLine {
        bounds: [left, top, right, bottom],
        corners: [[left, top], [right, top], [right, bottom], [left, bottom]],
    }
}

fn steps(strip: &LineStrip, start: f64, across: f64, down: f64) -> Vec<u8> {
    let real = |place: usize| u32::try_from(place).map_or(0.0, f64::from);
    let cells = (0..STRIP_HEIGHT).flat_map(|row| (0..strip.width).map(move |column| [row, column]));
    let tones = cells.map(|[row, column]| {
        let tone = start + across * real(column) / real(strip.width) + down * real(row) / real(STRIP_HEIGHT);
        (0..=u8::MAX).min_by(|one, other| (f64::from(*one) - tone).abs().total_cmp(&(f64::from(*other) - tone).abs()))
    });
    tones.map(Option::unwrap_or_default).collect()
}

fn unlike(strip: &LineStrip, wanted: &[u8]) -> usize {
    strip.bytes.iter().zip(wanted).filter(|(one, other)| one != other).count()
}

#[test]
fn a_level_line_is_cut_with_a_little_room_on_every_side() {
    let strips = line_strips(&sloping(), &[level([20.3, 30.2, 80.3, 40.2])]);
    let [strip] = strips.as_slice() else { return assert_eq!(strips.len(), 1) };
    assert_eq!((strip.line, strip.width, strip.bytes.len()), (0, 335, 335 * STRIP_HEIGHT));
    assert_eq!(unlike(strip, &steps(strip, 48.7, 61.8, 11.8)), 0);
}

#[test]
fn a_slanted_line_is_cut_along_its_slope_with_more_room_above_and_below() {
    let corners = [[20.0, 30.0], [80.0, 42.0], [80.0, 52.0], [20.0, 40.0]];
    let slanted = TextLine { bounds: [20.0, 30.0, 80.0, 52.0], corners };
    let strips = line_strips(&sloping(), &[level([5.0, 5.0, 5.0, 5.0]), slanted]);
    let [strip] = strips.as_slice() else { return assert_eq!(strips.len(), 1) };
    assert_eq!([strip.line, strip.width], [1, 296]);
    let side = 72.0 * 0.9 / 61.188_234;
    assert_eq!(unlike(strip, &steps(strip, 50.0 - side - 1.8, 2.0_f64.mul_add(side, 72.0), 13.6)), 0);
    let nearly = |rise: f64| {
        let tilted = [[20.0, 30.0], [80.0, 30.0 + rise], [80.0, 40.0 + rise], [20.0, 40.0]];
        line_strips(&sloping(), &[TextLine { bounds: [20.0, 30.0, 80.0, 40.0], corners: tilted }])
    };
    let widths = [0.5, 0.75, -0.5, -0.75].map(|rise| nearly(rise).iter().map(|cut| cut.width).sum::<usize>());
    assert_eq!(widths, [335, 291, 335, 291]);
}

#[test]
fn a_tall_line_is_cut_twice_turned_either_way() {
    let strips = line_strips(&sloping(), &[level([40.0, 20.0, 50.0, 80.5])]);
    let [up, down] = strips.as_slice() else { return assert_eq!(strips.len(), 2) };
    assert_eq!([[up.line, up.width], [down.line, down.width]], [[0, 293], [0, 293]]);
    assert_eq!(unlike(up, &steps(up, 120.5 + 0.9 - 1.8, -62.3, 13.6)), 0);
    assert_eq!(unlike(down, &steps(down, 70.0 - 0.9 + 1.8, 62.3, -13.6)), 0);
    assert_eq!(line_strips(&sloping(), &[level([40.0, 20.0, 50.0, 50.0])]).len(), 1);
}

#[test]
fn a_line_too_small_or_too_long_gives_no_strip() {
    let count = |bounds: [f64; 4]| line_strips(&sloping(), &[level(bounds)]).len();
    assert_eq!([count([10.0, 10.0, 60.0, 12.9]), count([10.0, 10.0, 60.0, 13.0])], [0, 1]);
    assert_eq!([count([10.0, 10.0, 12.9, 13.0]), count([10.0, 10.0, 13.0, 13.0])], [0, 1]);
    assert_eq!([count([0.0, 10.0, 453.0, 13.0]), count([0.0, 10.0, 452.0, 13.0])], [0, 1]);
    let upright = |height: f64| {
        let corners = [[10.0, 10.0], [13.0, 11.0], [13.0, 11.0 + height], [10.0, 10.0 + height]];
        line_strips(&sloping(), &[TextLine { bounds: [10.0, 10.0, 60.0, 60.0], corners }]).len()
    };
    assert_eq!([upright(25.0), upright(60.0)], [1, 1]);
}

#[test]
fn a_strip_over_the_edge_of_the_page_repeats_the_edge() {
    let page = toned(4, 40, |row, column| {
        if row == 0 {
            200
        } else if column == 0 {
            90
        } else {
            10
        }
    });
    let strips = line_strips(&page, &[level([0.0, 0.0, 40.0, 4.0])]);
    let [strip] = strips.as_slice() else { return assert_eq!(strips.len(), 1) };
    let row = |row: usize| strip.bytes.chunks(strip.width).nth(row).unwrap_or(&[]);
    assert_eq!((strip.width, row(0).iter().all(|tone| *tone == 200)), (552, true));
    let last = row(STRIP_HEIGHT - 1);
    assert_eq!((last.first(), last.get(4), last.last()), (Some(&90), Some(&90), Some(&10)));
}

#[test]
fn strips_stand_in_a_batch_of_one_width_with_white_after_them() {
    let strip = |width: usize, tone: u8| LineStrip { line: 0, width, bytes: vec![tone; width * STRIP_HEIGHT] };
    let ink = strips_ink(&[strip(2, 0), strip(4, 204)], 4);
    let (first, second) = ink.split_at(4 * STRIP_HEIGHT);
    assert_eq!(first, [1.0, 1.0, 0.0, 0.0].repeat(STRIP_HEIGHT));
    assert_eq!(second, [1.0 - 204.0_f32 / 255.0; 4].repeat(STRIP_HEIGHT));
    assert_eq!(strips_ink(&[], 4), [0.0; 0]);
}

#[test]
fn lines_of_any_shape_give_whole_strips_or_none() -> Tested {
    let mut seeded = Seeded::new(47);
    let page = sloping();
    let mut met = [0_usize; 2];
    for round in 0..300 {
        let unit = if round % 3 == 0 { 0.001 } else { 0.1 };
        let mut place = || u16::try_from(seeded.below(3000)).map(|drawn| (f64::from(drawn) - 900.0) * unit);
        let corners = [[place()?, place()?], [place()?, place()?], [place()?, place()?], [place()?, place()?]];
        let line = TextLine { bounds: [place()?, place()?, place()?, place()?], corners };
        let strips = line_strips(&page, &[line]);
        let whole =
            |strip: &&LineStrip| strip.bytes.len() == strip.width * STRIP_HEIGHT && (4..=8192).contains(&strip.width);
        assert_eq!(strips.iter().filter(whole).count(), strips.len());
        *met.get_mut(usize::from(!strips.is_empty())).ok_or("a kind")? += 1;
    }
    let odd = TextLine { bounds: [f64::NAN; 4], corners: [[f64::INFINITY, f64::NAN]; 4] };
    assert_eq!(line_strips(&page, &[odd]), []);
    assert!(met.iter().all(|met| *met > 20), "{met:?}");
    Ok(())
}
