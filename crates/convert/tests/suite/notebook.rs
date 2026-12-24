use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::html_text::{block, prose};
use crate::office::{Tested, convert};

const UNREAD: &str = "is not a notebook that can be read";

fn notebook(json: &str) -> Tested<Vec<Piece>> {
    convert("notes.ipynb", json.as_bytes().to_vec())
}

fn code(text: &str) -> Piece {
    block(Kind::Code, text)
}

#[test]
fn a_markdown_cell_is_read_as_markdown() -> Tested<()> {
    let json = concat!(
        r###"{"cells":[{"cell_type":"markdown","source":["# Harbor\n","\n","## Tides\n","Ferries leave\n","###,
        r###""at dawn.\n","\n","- rope\n","- lantern\n","\n","```py\n","x = 1\n","```\n","| a |\n","| - |"]}]}"###,
    );
    let expected = [
        block(Kind::Heading(1), "Harbor"),
        block(Kind::Heading(2), "Tides"),
        prose("Ferries leave\nat dawn."),
        block(Kind::Item, "- rope"),
        block(Kind::Item, "- lantern"),
        code("```py\nx = 1\n```"),
        block(Kind::Table, "| a |\n| - |"),
    ];
    assert_eq!(notebook(json)?, expected);
    Ok(())
}

#[test]
fn a_heading_longer_than_a_title_may_be_keeps_its_whole_line() -> Tested<()> {
    let line = "ferry ".repeat(100);
    let json = format!(r##"{{"cells":[{{"cell_type":"markdown","source":["# {line}\n","leave"]}}]}}"##);
    assert_eq!(notebook(&json)?, [block(Kind::Heading(1), line.trim_end()), prose("leave")]);
    Ok(())
}

#[test]
fn a_code_cell_gives_its_source_and_then_each_output_that_has_text() -> Tested<()> {
    let json = r#"{"cells":[{"cell_type":"code","source":["total = 3\n","print(total)"],"outputs":[
        {"output_type":"stream","name":"stdout","text":["3\n","done\n"]},
        {"output_type":"execute_result","data":{"text/plain":"'Northvale'","image/png":"iVBORw0KGgo="}},
        {"output_type":"display_data","data":{"image/png":"iVBORw0KGgo="}},
        {"output_type":"display_data","data":{"text/plain":["<Figure\n"," size 2>"]}},
        {"output_type":"error","ename":"ValueError","evalue":"no tide","traceback":["long"]},
        {"output_type":"error","ename":"KeyboardInterrupt","evalue":""},
        {"output_type":"error","evalue":"only a value"},
        {"output_type":"stream","text":"\n\n"},
        {"output_type":"stream","text":"text wins","data":{"text/plain":"not this"}}
    ]}]}"#;
    let expected = [
        code("total = 3\nprint(total)"),
        code("3\ndone"),
        code("'Northvale'"),
        code("<Figure\n size 2>"),
        code("ValueError: no tide"),
        code("KeyboardInterrupt"),
        code("only a value"),
        code("text wins"),
    ];
    assert_eq!(notebook(json)?, expected);
    Ok(())
}

#[test]
fn raw_cells_are_paragraphs_and_other_types_are_left_out() -> Tested<()> {
    let json = r#"{"cells":[
        {"cell_type":"raw","source":"Kept as written."},
        {"cell_type":"widget","source":"left out"},
        {"source":"no type"},
        {"cell_type":"raw","source":"\r\n\n  indented line  \n\n"}
    ]}"#;
    assert_eq!(notebook(json)?, [prose("Kept as written."), prose("  indented line")]);
    Ok(())
}

#[test]
fn empty_cells_give_nothing() -> Tested<()> {
    let json = r#"{"cells":[
        {"cell_type":"markdown","source":""},
        {"cell_type":"markdown"},
        {"cell_type":"code","source":[],"outputs":[]},
        {"cell_type":"code","source":null},
        {"cell_type":"raw","source":" \n\t "},
        {"cell_type":"heading","source":""}
    ]}"#;
    assert_eq!(notebook(json)?, Vec::<Piece>::new());
    Ok(())
}

#[test]
fn an_output_is_read_though_its_cell_has_no_source() -> Tested<()> {
    let json = r#"{"cells":[{"cell_type":"code","outputs":[{"text":"left over"}]}]}"#;
    assert_eq!(notebook(json)?, [code("left over")]);
    Ok(())
}

#[test]
fn the_third_format_is_read_from_its_worksheets() -> Tested<()> {
    let json = r#"{"nbformat":3,"worksheets":[
        {"cells":[
            {"cell_type":"heading","level":2,"source":"Tides"},
            {"cell_type":"heading","source":["Harbor"]},
            {"cell_type":"heading","level":0,"source":"Low"},
            {"cell_type":"heading","level":9,"source":"Deep"},
            {"cell_type":"code","input":["a = 1\n","a"],"language":"python","outputs":[
                {"output_type":"pyout","text":["1"]},
                {"output_type":"pyerr","ename":"OSError","evalue":"gone"}
            ]}
        ]},
        {"cells":[{"cell_type":"markdown","source":"Second sheet."}]}
    ]}"#;
    let expected = [
        block(Kind::Heading(2), "Tides"),
        block(Kind::Heading(1), "Harbor"),
        block(Kind::Heading(1), "Low"),
        block(Kind::Heading(6), "Deep"),
        code("a = 1\na"),
        code("1"),
        code("OSError: gone"),
        prose("Second sheet."),
    ];
    assert_eq!(notebook(json)?, expected);
    Ok(())
}

#[test]
fn unknown_keys_are_ignored_wherever_they_stand() -> Tested<()> {
    let picture = "iVBORw0K".repeat(1 << 15);
    let json = format!(
        concat!(
            r#"{{"metadata":{{"kernelspec":{{"name":"python3"}}}},"nbformat":4,"extra":[1,null],"cells":[{{"#,
            r#""cell_type":"code","execution_count":7,"metadata":{{"tags":[]}},"id":"a1","source":"plot()","#,
            r#""outputs":[{{"output_type":"display_data","metadata":{{}},"data":{{"image/png":"{}"}}}}]}}]}}"#,
        ),
        picture
    );
    assert_eq!(notebook(&json)?, [code("plot()")]);
    Ok(())
}

#[test]
fn an_object_without_cells_gives_no_blocks() -> Tested<()> {
    let read = [notebook("{}")?, notebook(r#"{"nbformat":4}"#)?, notebook(r#"{"cells":[]}"#)?];
    assert_eq!(read, [Vec::new(), Vec::new(), Vec::new()]);
    Ok(())
}

#[test]
fn what_is_no_notebook_is_refused_with_the_reason_of_the_json_reader() -> Tested<()> {
    let cases = [
        ("", "EOF while parsing a value at line 1 column 0"),
        ("nonsense", "expected ident at line 1 column 2"),
        ("[1]", "invalid type: sequence, expected an object at line 1 column 0"),
        ("[]", "invalid type: sequence, expected an object at line 1 column 0"),
        (r#"{"cells":[["code","x"]]}"#, "invalid type: sequence, expected an object at line 1 column 10"),
        (r#"{"cells":5}"#, "invalid type: integer `5`, expected a sequence at line 1 column 10"),
        (r#""a notebook""#, r#"invalid type: string "a notebook", expected an object at line 1 column 12"#),
        (r#"{"cells":[{"cell_type":1}]}"#, "invalid type: integer `1`, expected a string at line 1 column 24"),
        (
            r#"{"cells":[{"cell_type":"code","source":5}]}"#,
            "invalid type: integer `5`, expected a text or its lines at line 1 column 40",
        ),
        (
            r#"{"cells":[{"cell_type":"code","outputs":{}}]}"#,
            "invalid type: map, expected a sequence at line 1 column 40",
        ),
        (
            r#"{"cells":[{"cell_type":"heading","level":300}]}"#,
            "invalid value: integer `300`, expected u8 at line 1 column 44",
        ),
        (r#"{"worksheets":[5]}"#, "invalid type: integer `5`, expected an object at line 1 column 16"),
        (r#"{"worksheets":5}"#, "invalid type: integer `5`, expected a sequence at line 1 column 15"),
    ];
    for (json, reason) in cases {
        let refusal = notebook(json).err().ok_or("a refusal")?;
        assert_eq!(refusal.to_string(), format!("{UNREAD}: {reason}"), "{json}");
    }
    Ok(())
}

#[test]
fn members_that_are_null_read_as_absent() -> Tested<()> {
    let json = concat!(
        r#"{"cells":[{"cell_type":"code","source":"x = 1","outputs":[{"data":null,"text":null,"ename":null}]},"#,
        r#"{"cell_type":null,"source":"left out"},{"cell_type":"raw","source":"kept","outputs":null}],"#,
        r#""worksheets":null}"#,
    );
    assert_eq!(notebook(json)?, [code("x = 1"), prose("kept")]);
    Ok(())
}

#[test]
fn a_notebook_that_begins_with_a_byte_order_mark_is_read() -> Tested<()> {
    let json = "\u{feff}{\"cells\":[{\"cell_type\":\"raw\",\"source\":\"harbor\"}]}";
    assert_eq!(notebook(json)?, [prose("harbor")]);
    Ok(())
}

#[test]
fn numbers_that_are_none_where_a_program_of_python_wrote_them_do_not_cost_the_notebook() -> Tested<()> {
    let of = |value: &str, words: &str| {
        format!(
            r#"{{"cells":[{{"cell_type":"markdown","source":"{words}"}}],"metadata":{{"a":{value},"b":[{value},1]}}}}"#
        )
    };
    let read = |json: String| notebook(&json);
    for value in ["NaN", "Infinity", "-Infinity"] {
        assert_eq!(read(of(value, "Tides"))?, [prose("Tides")], "{value}");
    }
    let quoted = r#"a NaN, \"-Infinity\" and \\"#;
    assert_eq!(read(of("NaN", quoted))?, [prose("a NaN, \"-Infinity\" and \\")]);
    for broken in ["Nan", "-NaN", "NaNs", "infinity"] {
        let refusal = read(of(broken, "Tides")).err().map(|fault| fault.to_string());
        assert_eq!(refusal.as_deref().and_then(|told| told.split(": ").next()), Some(UNREAD), "{broken}");
    }
    Ok(())
}
