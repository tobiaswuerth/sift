use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::html_text::{block, prose};
use crate::office::{Tested, convert};

const SHOWN_ROOM: usize = 256 << 10;
const GOES_ON: &str = "[the output goes on: sift keeps the first 256 KiB of a cell's outputs]";
const FRAME_PLAIN: &str = "    boat  berth\\n0  Heron      4";
const FRAME_WEB: &str = concat!(
    "<div>\\n<style scoped>\\n    .dataframe thead th {\\n        text-align: right;\\n    }\\n</style>\\n",
    "<table border=\\\"1\\\" class=\\\"dataframe\\\">\\n  <thead>\\n    <tr style=\\\"text-align: right;\\\">\\n",
    "      <th></th>\\n      <th>boat</th>\\n      <th>berth</th>\\n    </tr>\\n  </thead>\\n  <tbody>\\n    <tr>\\n",
    "      <th>0</th>\\n      <td>Heron</td>\\n      <td>4</td>\\n    </tr>\\n  </tbody>\\n</table>\\n</div>",
);

fn code(text: &str) -> Piece {
    block(Kind::Code, text)
}

fn shown(outputs: &str) -> Tested<Vec<Piece>> {
    let json = format!(r#"{{"cells":[{{"cell_type":"code","source":"","outputs":[{outputs}]}}]}}"#);
    convert("notes.ipynb", json.into_bytes())
}

fn data(bundle: &str) -> String {
    format!(r#"{{"output_type":"display_data","metadata":{{}},"data":{{{bundle}}}}}"#)
}

#[test]
fn an_output_that_is_a_table_is_read_as_a_table() -> Tested<()> {
    let frame = data(&format!(r#""text/html":"{FRAME_WEB}","text/plain":"{FRAME_PLAIN}""#));
    let expected = block(Kind::Table, "|  | boat | berth |\n| --- | --- | --- |\n| 0 | Heron | 4 |");
    assert_eq!(shown(&frame)?, [expected]);
    Ok(())
}

#[test]
fn a_web_output_whose_plain_form_only_names_an_object_is_read_and_its_headings_are_text() -> Tested<()> {
    let web = r#""text/html":["<h3>Harbor notice</h3>","<p>The <b>north pier</b> is closed.</p>"]"#;
    let expected = [prose("Harbor notice"), prose("The north pier is closed.")];
    for plain in [r#","text/plain":"<IPython.core.display.HTML object>""#, r#","text/plain":"""#, ""] {
        assert_eq!(shown(&data(&format!("{web}{plain}")))?, expected, "{plain}");
    }
    Ok(())
}

#[test]
fn a_web_output_without_a_table_beside_plain_words_leaves_the_plain_words() -> Tested<()> {
    let output = data(r#""text/html":"<div>Rerun this cell to show the model.</div>","text/plain":"Ridge(alpha=2)""#);
    assert_eq!(shown(&output)?, [code("Ridge(alpha=2)")]);
    Ok(())
}

#[test]
fn a_web_output_without_words_leaves_the_name_of_the_object() -> Tested<()> {
    let named = "<IPython.core.display.HTML object>";
    let output = data(&format!(r#""text/html":"<script>draw()</script>","text/plain":"{named}""#));
    assert_eq!(shown(&output)?, [code(named)]);
    Ok(())
}

#[test]
fn a_markdown_output_is_read_where_the_plain_form_only_names_an_object() -> Tested<()> {
    let output =
        data(r#""text/markdown":"**Tide table** for June","text/plain":"<IPython.core.display.Markdown object>""#);
    assert_eq!(shown(&output)?, [prose("**Tide table** for June")]);
    Ok(())
}

#[test]
fn formed_outputs_beyond_the_room_of_a_cell_end_with_a_line_that_says_so() -> Tested<()> {
    let words = "a".repeat(SHOWN_ROOM / 2);
    let half = data(&format!(r#""text/html":"<p>{words}</p>""#));
    let expected = [prose(&words), prose(GOES_ON)];
    assert_eq!(shown(&[half.clone(), data(r#""text/html":"<p>b</p>""#), half.clone(), half].join(","))?.len(), 3);
    let over = data(&format!(r#""text/html":"<p>{words}a</p><p>c</p>""#));
    let first = data(&format!(r#""text/html":"<p>{words}</p>""#));
    assert_eq!(shown(&[first, over, data(r#""text/plain":"later""#)].join(","))?, expected);
    Ok(())
}

#[test]
fn a_web_output_cut_by_the_room_gives_its_plain_words_or_else_says_that_it_goes_on() -> Tested<()> {
    let long = format!("<p>Tide</p><!--{}-->", "x".repeat(SHOWN_ROOM));
    let worded = data(&format!(r#""text/html":"{long}<table><tr><td>a</td></tr></table>","text/plain":"Ridge()""#));
    assert_eq!(shown(&worded)?, [code("Ridge()")]);
    assert_eq!(shown(&data(&format!(r#""text/html":"{long}""#)))?, [prose("Tide"), prose(GOES_ON)]);
    Ok(())
}

#[test]
fn a_web_output_that_is_refused_is_named_and_the_notebook_read_on() -> Tested<()> {
    let wide = format!("<table><tr>{}</tr></table>", "<td>a".repeat(20_000));
    let read = shown(&[data(&format!(r#""text/html":"{wide}""#)), data(r#""text/plain":"4""#)].join(","))?;
    let said = read.first().map(|piece| piece.text.starts_with("[an output of this cell cannot be read: "));
    assert_eq!((said, read.last()), (Some(true), Some(&code("4"))));
    let worded = shown(&data(&format!(r#""text/html":"{wide}","text/plain":"4""#)))?;
    assert_eq!(worded, [code("4")]);
    Ok(())
}

#[test]
fn a_printed_text_beside_a_web_form_wins() -> Tested<()> {
    let output = r#"{"text":"printed","data":{"text/html":"<p>formed</p>"}}"#;
    assert_eq!(shown(output)?, [code("printed")]);
    Ok(())
}

#[test]
fn the_attachments_of_a_cell_are_named_as_not_read() -> Tested<()> {
    let source = r#""source":"The pier: ![the pier](attachment:pier.png)""#;
    let files = r#""attachments":{"pier.png":{"image/png":"iVBORw0KGgo="},"map.png":{}}"#;
    let cells = [
        format!(r#"{{"cell_type":"markdown",{source},{files}}}"#),
        r#"{"cell_type":"raw","source":"Kept.","attachments":{}}"#.to_owned(),
        r#"{"cell_type":"raw","source":"Kept too.","attachments":null}"#.to_owned(),
    ];
    let expected = [
        prose("The pier: ![the pier](attachment:pier.png)"),
        prose("[attached to this cell and not read: pier.png, map.png]"),
        prose("Kept."),
        prose("Kept too."),
    ];
    assert_eq!(convert("notes.ipynb", format!(r#"{{"cells":[{}]}}"#, cells.join(",")).into_bytes())?, expected);
    Ok(())
}

#[test]
fn attachments_that_are_no_object_are_passed_over() -> Tested<()> {
    for odd in ["[]", r#"["pier.png"]"#, r#"[{"pier.png":[1]}]"#, "4", "-4", "0.5", "true", r#""pier.png""#] {
        let json = format!(r#"{{"cells":[{{"cell_type":"raw","source":"Kept.","attachments":{odd}}}]}}"#);
        assert_eq!(convert("notes.ipynb", json.into_bytes())?, [prose("Kept.")], "{odd}");
    }
    Ok(())
}

#[test]
fn a_form_of_an_output_that_is_no_text_is_passed_over() -> Tested<()> {
    for odd in ["{}", r#"{"a":["<p>x</p>",{}]}"#, "[]", "[{},4]", "4", "-4", "0.5", "false", "null"] {
        for form in ["text/html", "text/markdown"] {
            let beside = data(&format!(r#""{form}":{odd},"text/plain":"<IPython.core.display.HTML object>""#));
            let read = shown(&[beside, data(r#""text/plain":"4""#)].join(","))?;
            assert_eq!(read, [code("<IPython.core.display.HTML object>"), code("4")], "{form} {odd}");
        }
        let plain = data(&format!(r#""text/plain":{odd},"text/html":"<p>Tide</p>""#));
        assert_eq!(shown(&plain)?, [prose("Tide")], "{odd}");
    }
    Ok(())
}

#[test]
fn a_form_that_is_not_shown_does_not_cut_the_outputs_of_its_cell() -> Tested<()> {
    let long = "x".repeat(SHOWN_ROOM + 1);
    let table = format!(
        r#""text/html":"<table><tr><td>Boat</td><td>Pier</td></tr><tr><td>Heron</td><td>4</td></tr></table>","text/markdown":"{long}""#
    );
    let followed = |output: &str| shown(&[data(output), data(r#""text/plain":"4""#)].join(","));
    assert_eq!(followed(&table)?, [block(Kind::Table, "| Boat | Pier |\n| --- | --- |\n| Heron | 4 |"), code("4")]);
    let written = format!(r#""text/html":"<!--{long}-->","text/markdown":"Tide""#);
    assert_eq!(followed(&written)?, [prose("Tide"), code("4")]);
    let cut = followed(&format!(r#""text/markdown":"Tide\n\n{long}""#))?;
    assert_eq!(cut.last(), Some(&prose(GOES_ON)));
    Ok(())
}

#[test]
fn an_output_that_fills_the_room_of_a_cell_is_told_whole() -> Tested<()> {
    let words = "a".repeat(SHOWN_ROOM);
    assert_eq!(shown(&data(&format!(r#""text/plain":"{words}""#)))?, [code(&words)]);
    let half = "a".repeat(SHOWN_ROOM / 2);
    let output = data(&format!(r#""text/html":"<p>{half}</p>""#));
    assert_eq!(shown(&[output.as_str(), &output].join(","))?, [prose(&half), prose(&half)]);
    Ok(())
}
