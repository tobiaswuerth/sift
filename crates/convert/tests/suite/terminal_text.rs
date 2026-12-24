use sift_core::text::Kind;

use crate::html_text::block;
use crate::office::{Tested, convert};

fn printed(output: &str) -> Tested<Vec<String>> {
    let json = format!("{{\"cells\":[{{\"cell_type\":\"code\",\"source\":\"x\",\"outputs\":[{output}]}}]}}");
    let read = convert("notes.ipynb", json.into_bytes())?;
    assert_eq!(read.first(), Some(&block(Kind::Code, "x")));
    Ok(read.into_iter().skip(1).map(|piece| piece.text).collect())
}

fn stream(text: &str) -> Tested<Vec<String>> {
    printed(&format!("{{\"output_type\":\"stream\",\"text\":\"{text}\"}}"))
}

#[test]
fn the_colours_of_a_printed_output_are_no_text() -> Tested<()> {
    let cases = [
        (r"\u001b[1mTotal\u001b[0m 5 \u001b[38;5;196mred\u001b[m", "Total 5 red"),
        (r"a\u001b[2K\u001b[1Gb\u001b[?25l", "ab"),
        (r"\u001b]8;;https://example.org\u0007link\u001b]8;;\u0007 on", "link on"),
        (r"\u001b]0;title\u001b\\link", "link"),
        (r"\u001b(Ba\u001b)0b\u001bMc\u001b7d", "abcd"),
        (r"a\u001b[31", "a"),
        (r"a\u001b", "a"),
        (r"a\u001b]0;never ended", "a"),
        (r"a\u001b[31é b", "aé b"),
        (r"a [31m b", "a [31m b"),
    ];
    for (text, shown) in cases {
        assert_eq!(stream(text)?, [shown], "{text}");
    }
    let error = r#"{"output_type":"error","ename":"KeyError","evalue":"\u001b[31mno tide\u001b[0m"}"#;
    assert_eq!(printed(error)?, ["KeyError: no tide"]);
    let shown = r#"{"output_type":"display_data","data":{"text/plain":"\u001b[1mTotal\u001b[0m"}}"#;
    assert_eq!(printed(shown)?, ["Total"]);
    Ok(())
}

#[test]
fn a_line_that_was_written_over_shows_its_last_words() -> Tested<()> {
    let cases = [
        (r"10%\r50%\r100%\ndone", "100%\ndone"),
        (r"a\r\nb\r\n", "a\nb"),
        (r"10%\r100%\r\ndone", "100%\ndone"),
        (r"a\r\r\nb", "a\nb"),
        (r"100%\r", "100%"),
    ];
    for (text, shown) in cases {
        assert_eq!(stream(text)?, [shown], "{text}");
    }
    Ok(())
}

#[test]
fn a_formula_without_a_plain_form_is_told_as_it_is_written() -> Tested<()> {
    let output = |data: &str| printed(&format!("{{\"output_type\":\"display_data\",\"data\":{{{data}}}}}"));
    let latex = r#""text/latex":["$x^2$ ","$y$"]"#;
    assert_eq!(output(latex)?, ["$x^2$ $y$"]);
    assert_eq!(output(&format!(r#"{latex},"text/plain":"<IPython.core.display.Latex object>""#))?, ["$x^2$ $y$"]);
    assert_eq!(output(&format!(r#"{latex},"text/plain":"x**2""#))?, ["x**2"]);
    let long = output(&format!(r#""text/latex":"{}""#, "x".repeat((256 << 10) + 1)))?;
    assert!(long.last().is_some_and(|note| note.starts_with("[the output goes on")), "{}", long.len());
    assert_eq!(output(&format!(r#"{latex},"text/markdown":"*x*""#))?, ["*x*"]);
    assert_eq!(output(r#""text/latex":" ","text/plain":"<IPython object>""#)?, ["<IPython object>"]);
    Ok(())
}

#[test]
fn the_colours_of_a_log_are_no_text() -> Tested<()> {
    let log = b"\x1b[32mINFO\x1b[0m quay open\n\x1b[31mERROR\x1b[0m tide late\n".to_vec();
    assert_eq!(convert("quay.log", log)?, [block(Kind::Paragraph, "INFO quay open\nERROR tide late")]);
    let cut = b"quay open\n\x1b]0;cut off\nERROR tide late\n\x1b]0;a\x07b\n".to_vec();
    assert_eq!(convert("quay.log", cut)?, ["quay open", "ERROR tide late\nb"].map(|said| block(Kind::Paragraph, said)));
    Ok(())
}
