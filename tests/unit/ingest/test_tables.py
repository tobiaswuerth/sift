import re

from hypothesis import given
from hypothesis import strategies as st

from sift.ingest.tables import markdown_tables

CELL = st.text(
    st.characters(codec="utf-8", exclude_characters="|\\<>&\r\n\t\x0b\x0c\x1c\x1d\x1e\x1f\x85\xa0"), max_size=12
)


def html(rows: list[list[str]], head: str = "td") -> str:
    return (
        "<table>"
        + "".join("<tr>" + "".join(f"<{head}>{cell}</{head}>" for cell in row) + "</tr>" for row in rows)
        + "</table>"
    )


def cells(markdown: str) -> list[list[str]]:
    lines = markdown.split("\n")
    assert re.fullmatch(r"\|( --- \|)+", lines[1])
    return [[cell.strip() for cell in line[1:-1].split(" | ")] for line in [lines[0], *lines[2:]]]


def test_a_table_of_plain_cells_becomes_a_markdown_table_headed_by_its_first_row() -> None:
    table = (
        "<table>\n  <tr>\n    <th>Item</th>\n    <th>2024</th>\n  </tr>\n"
        "  <tr>\n    <td>Dredging</td><td>1,200</td></tr>\n</table>"
    )
    found = markdown_tables(f"# Works\n\n{table}\n\nAfter it.")
    assert found == "# Works\n\n| Item | 2024 |\n| --- | --- |\n| Dredging | 1,200 |\n\nAfter it."


def test_a_cell_keeps_its_words_on_one_line_with_its_pipes_escaped_and_its_entities_read() -> None:
    table = (
        "<TABLE><tr><td>a | b</td><td>one<br>two\n three</td><td><b>bold</b> &amp; &lt;x&gt;</td><td></td></tr></TABLE>"
    )
    assert markdown_tables(table) == "| a \\| b | one two three | bold & <x> |  |\n| --- | --- | --- | --- |"


def test_every_table_of_a_page_is_turned_on_lines_of_its_own_and_the_text_around_them_kept() -> None:
    text = "intro\n" + html([["a"]]) + " middle " + html([["b", "c"], ["d", "e"]]) + "\nend"
    assert markdown_tables(text) == "intro\n| a |\n| --- |\n middle \n| b | c |\n| --- | --- |\n| d | e |\nend"


def test_a_table_markdown_cannot_hold_stays_as_the_model_wrote_it() -> None:
    kept = [
        '<table><tr><td colspan="2">both</td></tr><tr><td>a</td><td>b</td></tr></table>',
        "<table><tr><td rowspan=2>a</td><td>b</td></tr><tr><td>c</td></tr></table>",
        "<table><tr><td>a</td><td>b</td></tr><tr><td>c</td></tr></table>",
        "<table><caption>Costs</caption><tr><td>a</td></tr></table>",
        "<table><tr><td>a<table><tr><td>b</td></tr></table></td></tr></table>",
        "<table></table>",
        "<table><tr></tr></table>",
        "<table><td>a</td></table>",
        "<table><td>x</td><tr><td>a</td></tr></table>",
        "<table><tr><td>never closed",
    ]
    for table in kept:
        assert markdown_tables(f"x {table} y") == f"x {table} y"


def test_cells_left_open_close_where_the_next_cell_or_row_begins() -> None:
    assert markdown_tables("<table><tr><td>a<td>b<tr><td>c<td>d</table>") == "| a | b |\n| --- | --- |\n| c | d |"


def test_spans_of_one_are_no_spans_and_text_without_tables_is_left_alone() -> None:
    assert markdown_tables('<table><tr><td colspan="1">a</td></tr></table>') == "| a |\n| --- |"
    assert (
        markdown_tables("no table here, | pipes and <b>tags</b> stay") == "no table here, | pipes and <b>tags</b> stay"
    )


@given(st.lists(st.lists(CELL, min_size=3, max_size=3), min_size=1, max_size=6), st.sampled_from(["td", "th"]))
def test_a_plain_table_keeps_every_cell_in_its_place_and_turning_it_again_changes_nothing(
    rows: list[list[str]], head: str
) -> None:
    found = markdown_tables(html(rows, head))
    assert cells(found) == [[" ".join(cell.split()) for cell in row] for row in rows]
    assert markdown_tables(found) == found
