use sift_core::fields::FieldValue;
use sift_core::page::{PageToRead, ReadingCause};
use sift_proto::converting::Sent;
use sift_proto::readout::Readout;

use crate::office::Tested;
use crate::pdf_kit::{Sheet, read_pdf};
use crate::pdf_reading::{LETTER_PAGE, PICTURE, dot, sheet, to_read};

const CURVE: &str = "100 400 m 140 520 180 300 220 400 c 260 500 300 300 340 400 c S ";

pub(crate) fn picture(place: [u32; 4]) -> String {
    let [left, bottom, wide, high] = place;
    format!("q {wide} 0 0 {high} {left} {bottom} cm /I Do Q ")
}

pub(crate) fn line(text: &str, left: u32, baseline: u32) -> String {
    format!("BT /F1 12 Tf {left} {baseline} Td ({text}) Tj ET ")
}

fn read(content: &str) -> Tested<Readout> {
    Ok(read_pdf("quay.pdf", Sent::Bytes(sheet(PICTURE, content, vec![dot()])))?.pop().ok_or("a readout")?)
}

fn areas(content: &str) -> Tested<Vec<[u8; 4]>> {
    let written = format!("{content}{}", line("The harbour plan of the northern quay", 72, 740));
    Ok(read(&written)?.to_read.iter().map(edges).collect())
}

const fn edges(page: &PageToRead) -> [u8; 4] {
    let area = page.view.area;
    [area.left(), area.bottom(), area.right(), area.top()]
}

fn box_path(place: [u32; 4]) -> String {
    let [left, bottom, wide, high] = place;
    format!("{left} {bottom} {wide} {high} re S ")
}

fn rule(height: u32) -> String {
    format!("72 {height} m 500 {height} l S ")
}

fn round_path(place: [u32; 2]) -> String {
    let [left, bottom] = place;
    let [right, top] = [left, bottom].map(|edge| edge.saturating_add(60));
    format!(
        "{left} {bottom} m {right} {bottom} {right} {top} {left} {top} c {left} {bottom} {right} {top} {right} {bottom} c h S "
    )
}

#[test]
fn a_picture_on_a_page_of_text_is_a_figure_to_read_with_its_part_its_area_and_a_margin() -> Tested<()> {
    let page = read(&format!("{}{}", line("Report", 72, 740), picture([153, 198, 306, 198])))?;
    let figure = page.to_read.first().ok_or("a figure")?;
    assert_eq!((page.to_read.len(), figure.view.page, figure.view.part, figure.cause), (1, 1, 1, ReadingCause::Figure));
    assert_eq!(edges(figure), [29, 29, 99, 67]);
    Ok(())
}

#[test]
fn figures_are_named_from_the_top_of_the_page_down_and_from_the_left() -> Tested<()> {
    let three = [picture([72, 100, 150, 100]), picture([380, 500, 150, 100]), picture([72, 500, 150, 100])].concat();
    assert_eq!(areas(&three)?, [[13, 78, 49, 99], [77, 78, 113, 99], [13, 14, 49, 35]]);
    Ok(())
}

#[test]
fn a_curve_and_three_shapes_are_a_figure_and_boxes_lines_and_two_shapes_are_none() -> Tested<()> {
    let curve = format!("100 400 m {} S ", "140 520 180 300 220 400 c 180 300 140 520 100 400 c ".repeat(6));
    assert_eq!(areas(&curve)?.len(), 1);
    let shapes = |count: u32| (0..count).map(|at| round_path([100 + at * 70, 400])).collect::<String>();
    assert_eq!((areas(&shapes(3))?.len(), areas(&shapes(2))?.len()), (1, 0));
    assert_eq!(areas(CURVE)?.len(), 0);
    let table: String = (0..9).map(|row| box_path([72, 300 + row * 20, 400, 20])).collect();
    let rules: String = (0..9).map(|row| rule(300 + row * 20)).collect();
    assert_eq!((areas(&table)?, areas(&rules)?), (Vec::new(), Vec::new()));
    Ok(())
}

fn bars(count: usize, paint: &str) -> String {
    let bars = ["100 400 24 40 re f ", "130 400 24 90 re f ", "160 400 24 60 re f "];
    let axes = "90 400 m 400 400 l S 90 400 m 90 600 l S ";
    format!("{axes}{paint} rg {}", bars.iter().take(count).copied().collect::<String>())
}

#[test]
fn three_filled_boxes_without_a_letter_are_the_bars_of_a_chart_and_with_letters_the_cells_of_a_table() -> Tested<()> {
    let drawn = |count: usize, paint: &str| {
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(areas(&bars(count, paint))?.len())
    };
    assert_eq!((drawn(3, "0.2 0.4 0.8")?, drawn(2, "0.2 0.4 0.8")?), (1, 0));
    assert_eq!((drawn(3, "0.9 0.9 0.77")?, drawn(3, "0.9 0.9 0.8")?), (1, 0));
    let empty: String = (0..5).map(|at| box_path([100 + at * 30, 400, 24, 60])).collect();
    assert_eq!(areas(&empty)?.len(), 0);
    let row = |at: u32| format!("0.4 g 72 {} 400 20 re f 1 g {}", 300 + at * 24, line("berth", 80, 305 + at * 24));
    assert_eq!(areas(&(0..6).map(row).collect::<String>())?.len(), 0);
    Ok(())
}

#[test]
fn what_leaves_no_mark_on_the_paper_is_no_figure() -> Tested<()> {
    let filled = |paint: &str| {
        let shapes = (0..3).map(|at| round_path([100 + at * 70, 400]).replace("S ", "f ")).collect::<String>();
        areas(&format!("{paint} {shapes}"))
    };
    assert_eq!((filled("0.9 g")?.len(), filled("1 g")?.len(), filled("0.99 g")?.len()), (1, 0, 0));
    let hidden = |ending: &str| {
        areas(&(0..3).map(|at| round_path([100 + at * 70, 400]).replace("S ", ending)).collect::<String>())
    };
    assert_eq!((hidden("n ")?.len(), hidden("S ")?.len()), (0, 1));
    assert_eq!(areas(&format!("q 0 0 20 20 re W n {} Q", picture([72, 200, 300, 300])))?, Vec::<[u8; 4]>::new());
    Ok(())
}

#[test]
fn a_figure_takes_in_what_is_drawn_beside_it_and_panels_side_by_side_are_one() -> Tested<()> {
    let panels =
        |apart: u32| areas(&format!("{}{}", picture([72, 400, 100, 100]), picture([172 + apart, 400, 100, 100])));
    assert_eq!((panels(24)?.len(), panels(48)?.len()), (1, 2));
    let framed = format!("{}{}", picture([100, 400, 100, 100]), box_path([90, 390, 300, 120]));
    assert_eq!(areas(&framed)?, [[16, 60, 84, 85]]);
    Ok(())
}

#[test]
fn a_figure_of_a_hundredth_of_the_page_is_read_and_a_smaller_or_a_narrow_one_is_not() -> Tested<()> {
    assert_eq!(areas(&picture([100, 400, 80, 80]))?.len(), 1);
    assert_eq!(areas(&picture([100, 400, 40, 60]))?.len(), 0);
    assert_eq!((areas(&picture([100, 100, 9, 600]))?.len(), areas(&picture([100, 100, 20, 600]))?.len()), (0, 1));
    Ok(())
}

fn within_cells(first: f32, count: f32, side: f32) -> [f32; 2] {
    [(first + 0.2) * side / 128.0, (first + count - 0.2) * side / 128.0]
}

fn on_cells(first: [f32; 2], count: [f32; 2]) -> [f32; 4] {
    let [left, right] = within_cells(first[0], count[0], 612.0);
    let [bottom, top] = within_cells(first[1], count[1], 792.0);
    [left, bottom, right, top]
}

fn picture_on(first: [f32; 2], count: [f32; 2]) -> String {
    let [left, bottom, right, top] = on_cells(first, count);
    format!("q {} 0 0 {} {left} {bottom} cm /I Do Q ", right - left, top - bottom)
}

fn shape_on(first: [f32; 2], count: [f32; 2]) -> String {
    let [left, bottom, right, top] = on_cells(first, count);
    format!(
        "{left} {bottom} m {right} {bottom} {right} {top} {left} {top} c {left} {bottom} {left} {top} {right} {top} c f "
    )
}

#[test]
fn a_figure_takes_164_cells_of_the_page_and_four_on_each_side() -> Tested<()> {
    for (count, figures) in [([4.0, 41.0], 1), ([4.0, 40.0], 0), ([3.0, 60.0], 0), ([41.0, 4.0], 1), ([60.0, 3.0], 0)] {
        assert_eq!(areas(&picture_on([20.0, 20.0], count))?.len(), figures, "{count:?}");
    }
    assert_eq!(areas(&picture_on([20.0, 20.0], [13.0, 13.0]))?, [[18, 18, 35, 35]]);
    Ok(())
}

#[test]
fn shapes_belong_together_across_one_empty_cell_and_panels_across_four() -> Tested<()> {
    let shapes = |empty: f32| {
        let at = [0.0, 1.0, 2.0].map(|place: f32| shape_on([place.mul_add(10.0 + empty, 20.0), 40.0], [10.0, 20.0]));
        areas(&at.concat())
    };
    assert_eq!((shapes(1.0)?.len(), shapes(2.0)?.len()), (1, 0));
    let panels = |empty: f32| {
        areas(&[picture_on([20.0, 40.0], [15.0, 15.0]), picture_on([35.0 + empty, 40.0], [15.0, 15.0])].concat())
    };
    assert_eq!((panels(4.0)?.len(), panels(5.0)?.len()), (1, 2));
    Ok(())
}

#[test]
fn shapes_are_followed_up_and_down_and_to_both_sides() -> Tested<()> {
    let falling = [
        shape_on([20.0, 20.0], [10.0, 20.0]),
        shape_on([31.0, 41.0], [14.0, 10.0]),
        shape_on([40.0, 30.0], [10.0, 10.0]),
    ];
    assert_eq!(areas(&falling.concat())?, [[18, 18, 52, 53]]);
    let leftward = [
        shape_on([42.0, 20.0], [10.0, 10.0]),
        shape_on([31.0, 25.0], [10.0, 20.0]),
        shape_on([20.0, 25.0], [10.0, 20.0]),
    ];
    assert_eq!(areas(&leftward.concat())?, [[18, 18, 54, 47]]);
    Ok(())
}

#[test]
fn a_shape_as_thin_as_a_line_counts_as_one_and_a_shading_as_a_picture() -> Tested<()> {
    let frame = box_path([100, 300, 300, 200]);
    let dash = |height: f32| {
        let one = |at: f32| shape_on([30.0, at.mul_add(8.0, 55.0)], [20.0, height]);
        areas(&format!("{frame}{}", [0.0, 1.0, 2.0].map(one).concat()))
    };
    assert_eq!((dash(0.7)?.len(), dash(1.2)?.len()), (0, 1));
    let shading = "/Shading << /S << /ShadingType 2 /ColorSpace /DeviceGray /Coords [100 0 400 0] \
                   /Function << /FunctionType 2 /Domain [0 1] /C0 [0] /C1 [1] /N 1 >> >> >>";
    let painted = format!("{} q 100 300 300 200 re W n /S sh Q", line("Report", 72, 740));
    assert_eq!(
        to_read(sheet(shading, &painted, Vec::new()))?.iter().map(edges).collect::<Vec<_>>(),
        [[18, 46, 86, 83]]
    );
    Ok(())
}

#[test]
fn what_is_painted_without_a_trace_of_colour_is_no_figure() -> Tested<()> {
    let page = |opacity: &str| {
        let resources = format!("/ExtGState << /G << /ca {opacity} >> >>");
        let shapes: String = (0..3).map(|at| round_path([100 + at * 70, 400]).replace("S ", "f ")).collect();
        to_read(sheet(&resources, &format!("{} /G gs 0.2 g {shapes}", line("Report", 72, 740)), Vec::new()))
    };
    assert_eq!((page("1")?.len(), page("0")?.len()), (1, 0));
    Ok(())
}

#[test]
fn panels_that_grew_together_take_in_what_their_common_area_reaches() -> Tested<()> {
    let steps = [picture_on([20.0, 20.0], [10.0, 10.0]), picture_on([34.0, 34.0], [10.0, 10.0])].concat();
    let corner = picture_on([40.0, 20.0], [10.0, 8.0]);
    assert_eq!(areas(&steps)?, [[18, 18, 46, 46]]);
    assert_eq!(areas(&format!("{steps}{corner}"))?, [[18, 18, 52, 46]]);
    Ok(())
}

#[test]
fn a_ground_under_the_whole_page_joins_nothing_unless_it_is_a_picture() -> Tested<()> {
    let ground = "q 0.9 g 0 0 612 792 re f Q ";
    let two = format!("{ground}{}{}", picture([72, 100, 150, 100]), picture([72, 500, 150, 100]));
    assert_eq!(areas(&two)?.len(), 2);
    Ok(())
}

#[test]
fn a_page_that_draws_more_than_16384_objects_beside_its_text_is_one_figure() -> Tested<()> {
    let drawing = |lines: usize| areas(&"100 100 m 500 500 l S ".repeat(lines));
    let written_beside = 1;
    assert_eq!(drawing(16_384 - written_beside)?, Vec::<[u8; 4]>::new());
    assert_eq!(drawing(16_385 - written_beside)?, [[0, 0, 128, 128]]);
    Ok(())
}

#[test]
fn of_more_than_eight_figures_on_a_page_the_rest_is_counted() -> Tested<()> {
    let many = |count: u32| {
        let place = |at: u32| picture([72 + at % 3 * 180, 60 + at / 3 * 160, 90, 90]);
        read(&format!("{}{}", (0..count).map(place).collect::<String>(), line("Report", 72, 740)))
    };
    let left_out = |page: &Readout| page.fields.iter().find(|field| field.name == "pictures_left_out").cloned();
    let (eight, eleven) = (many(8)?, many(11)?);
    assert_eq!((eight.to_read.len(), left_out(&eight)), (8, None));
    let told = FieldValue { name: "pictures_left_out".to_owned(), value: "3".to_owned() };
    assert_eq!((eleven.to_read.len(), left_out(&eleven)), (8, Some(told)));
    Ok(())
}

#[test]
fn a_page_that_is_read_whole_names_no_figure_beside_it() -> Tested<()> {
    let scan = to_read(sheet(PICTURE, "q 612 0 0 792 0 0 cm /I Do Q", vec![dot()]))?;
    assert_eq!(scan, [PageToRead::whole(1, ReadingCause::Wordless)]);
    Ok(())
}

#[test]
fn a_figure_on_a_page_that_does_not_begin_at_the_origin_is_placed_alike() -> Tested<()> {
    let content = format!("{}{}", line("Report", 1072, 2740), picture([1153, 2198, 306, 198]));
    let page =
        Sheet { boxes: "/MediaBox [1000 2000 1612 2792]", resources: PICTURE, content: &content, more: vec![dot()] };
    assert_eq!(to_read(page.bytes())?.iter().map(edges).collect::<Vec<_>>(), [[29, 29, 99, 67]]);
    assert!(LETTER_PAGE.contains("612 792"));
    Ok(())
}
