use sift_infer::lines::described::{described, described_text};
use sift_infer::lines::page_text::{RegionSaid, page_text};
use sift_testkit::seeded::Seeded;

const FIGURE: &str = "![title](90,74,485,99) # Umsatz je Hafen\n\n\
![text](91,113,486,130) Werte des Jahres in Tonnen.\n\n\
![chart](136,170,881,542) <table>\n  <thead>\n    <tr>\n      <th>Hafen</th>\n      <th>Umsatz</th>\n    </tr>\n  \
</thead>\n  <tbody>\n    <tr>\n      <td>Nordtal</td>\n      <td>305</td>\n    </tr>\n    <tr>\n      <td>S&uuml;d \
&amp; West</td>\n      <td>&dollar;50</td>\n    </tr>\n  </tbody>\n</table>\n\n\
![image](101,331,878,392) A crane lifts a\nred box [empty].\n";

#[test]
fn a_figure_keeps_its_words_its_table_and_what_a_picture_shows_and_loses_boxes_and_labels() {
    let wanted = "Umsatz je Hafen\n\nWerte des Jahres in Tonnen.\n\n| Hafen | Umsatz |\n| --- | --- |\n\
                  | Nordtal | 305 |\n| S&uuml;d & West | $50 |\n\n![A crane lifts a red box \\[empty\\].]()";
    assert_eq!(described_text(FIGURE), wanted);
    assert_eq!(described(FIGURE).as_deref(), Some(wanted));
}

#[test]
fn each_kind_of_block_is_written_by_its_own_rule() {
    let cases = [
        ("![image](0,0,1000,1000) a lighthouse", "![a lighthouse]()"),
        ("![chart](1,2,3,4) solid yellow circle", "![solid yellow circle]()"),
        ("![header_image](1,2,3,4) logo \"harbour\"", "![logo \"harbour\"]()"),
        ("![page_number](1,2,3,4) 12\n\n![text](1,2,3,4) Kept", "Kept"),
        ("![header](1,2,3,4) Above\n\n![footer](1,2,3,4) Below", "Above\n\nBelow"),
        ("![title](1,2,3,4) ### Third\n\n![title](1,2,3,4) #1 choice", "Third\n\n#1 choice"),
        ("![title](1,2,3,4) #\n\n![text](1,2,3,4) Set in", "Set in"),
        ("![text](1,2,3,4) One\n  ![image](1,2,3,4) a boat", "One\n\n![a boat]()"),
        ("![list](1,2,3,4)\n- one\n- two\n\n![list+](1,2,3,4)\n- three", "- one\n- two\n- three"),
        ("![text](1,2,3,4) It goes\n\n![text+](1,2,3,4) on.", "It goes\non."),
        ("![text+](1,2,3,4) on.", "on."),
        ("![code](1,2,3,4) ```\n# a note\n```", "```\n# a note\n```"),
        ("![formula](1,2,3,4) $$a < b$$", "$$a < b$$"),
        ("![image](1,2,3,4)", ""),
        ("![image](1,2,3,4) \n\n![image](1,2,3,4) a boat", "![a boat]()"),
    ];
    for (written, wanted) in cases {
        assert_eq!(described(written).as_deref(), Some(wanted), "{written}");
    }
}

#[test]
fn a_table_in_a_picture_is_kept_as_a_table() {
    let cases = [
        ("<table><tr><td>a</td><td>b</td></tr></table>", "| a | b |\n| --- | --- |"),
        ("Before <table><tr><td>a</td></tr></table> after", "Before\n\n| a |\n| --- |\n\nafter"),
        ("<table><tr><td>x<br>y</td><td>10<sup>6</sup></td></tr></table>", "| x y | 10^6 |\n| --- | --- |"),
        ("<table><tr><td><b>5</b> < 6</td><td>a|b</td></tr></table>", "| 5 < 6 | a\\|b |\n| --- | --- |"),
        (
            "<table>\n <thead>\n <tr>\n <th colspan=\"2\">all</th>\n </tr>\n </thead>\n <tr>\n <td>1</td>\n <td>2</td>\n \
             </tr>\n</table>",
            "<table>\n<tr><th colspan=\"2\">all</th></tr>\n<tr><td>1</td><td>2</td></tr>\n</table>",
        ),
        ("<table border=\"1\"><tr><td>a</td></tr></table>", "| a |\n| --- |"),
        ("<table></table>", ""),
        ("<table><tr><td></td></tr></table>", ""),
    ];
    for (table, wanted) in cases {
        assert_eq!(described_text(&format!("![chart](1,2,3,4) {table}")), wanted, "{table}");
    }
}

#[test]
fn what_was_cut_in_the_middle_loses_the_cell_or_the_mark_that_is_not_whole() {
    let whole = "![table](1,2,3,4) <table>\n<tr>\n<td>Nordtal</td>\n<td>305</td>\n</tr>\n<tr>\n<td>Altdorf</td>\n";
    for rest in ["", "<td>40", "<td>405</t", "<td>405</td"] {
        let said = described_text(&format!("{whole}{rest}"));
        assert_eq!(said, "| Nordtal | 305 |\n| --- | --- |\n| Altdorf |  |", "{rest}");
    }
    let spanned = "![table](1,2,3,4) <table>\n<tr>\n<td colspan=\"2\">a</td>\n</tr>\n<tr>\n<td>4";
    assert_eq!(described_text(spanned), "<table>\n<tr><td colspan=\"2\">a</td></tr>\n</table>");
    for rest in ["!", "![", "![te", "![text](1,2", "![text](1,2,3,4"] {
        assert_eq!(described_text(&format!("![text](1,2,3,4) Kept\n\n{rest}")), "Kept", "{rest}");
    }
}

#[test]
fn words_without_a_block_mark_are_no_description_and_stay_as_they_are() {
    for plain in [
        "",
        "A plain line",
        "![a boat](boat.png) here",
        "![](1,2,3,4)",
        "![Text](1,2,3,4) x",
        "![text](1,2,3) x",
        "![text](1,2,3,) x",
    ] {
        assert_eq!(described(plain), None, "{plain}");
        assert_eq!(described_text(plain), plain);
    }
    assert_eq!(described_text("Before\n\n![text](1,2,3,4) after\n"), "Before\n\nafter");
}

#[test]
fn a_described_picture_stands_at_its_place_in_the_text_of_its_page() {
    let at = |label: &'static str, top: f32, text: &'static str| RegionSaid {
        label,
        corners: [0.0, top, 100.0, top, 100.0, top + 9.0, 0.0, top + 9.0],
        text,
    };
    let page = [
        at("text", 0.0, "Above"),
        at("image", 10.0, "![image](0,0,1000,1000) a lighthouse"),
        at("image", 20.0, "![image](0,0,1000,1000)"),
        at("chart", 30.0, "![chart](0,0,9,9) <table><tr><td>a</td><td>1</td></tr></table>"),
        at("image", 40.0, "words of its lines"),
        at("text", 50.0, "Below"),
    ];
    let written = page_text(&page);
    let wanted =
        "Above\n\n![a lighthouse]()\n\n![]()\n\n| a | 1 |\n| --- | --- |\n\n![]()\n\nwords of its lines\n\nBelow";
    assert_eq!((written.text.as_str(), written.pictures), (wanted, vec![2, 4]));
}

#[test]
fn hostile_output_of_the_describer_is_written_without_a_mark_of_a_block() {
    let parts = [
        "![text](1,2,3,4)",
        "![image](0,0,9,9) ",
        "![",
        "](",
        ")",
        "<table>",
        "</table>",
        "<tr>",
        "</tr>",
        "<td>",
        "</td>",
        "<td colspan=\"2\">",
        "<",
        ">",
        "&amp;",
        "&",
        "\n",
        "\n\n",
        "# ",
        "|",
        "ü",
        "word ",
        "[",
        "]",
        "```",
        "<sup>",
    ];
    let mut seeded = Seeded::new(41);
    for _ in 0..4000 {
        let count = seeded.below(24);
        let written: String = (0..count)
            .filter_map(|_| usize::try_from(seeded.below(26)).ok().and_then(|at| parts.get(at)).copied())
            .collect();
        let said = described_text(&format!("![text](1,2,3,4) {written}"));
        assert!(!said.lines().any(|line| line.starts_with("![text](1,2,3,4)")), "{written:?} gives {said:?}");
        assert_eq!(said, said.trim(), "{written:?}");
    }
}
