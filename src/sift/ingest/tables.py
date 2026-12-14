import re
from html.parser import HTMLParser
from typing import final, override

TABLE = re.compile(r"<table\b[^>]*>.*?</table\s*>", re.IGNORECASE | re.DOTALL)
CELLS = frozenset({"td", "th"})
SPANS = frozenset({"colspan", "rowspan"})
ONE = "1"
LINE = "\n"


@final
class _Grid(HTMLParser):
    def __init__(self) -> None:
        super().__init__(convert_charrefs=True)
        self.rows: list[list[str]] = []
        self.cell: list[str] | None = None
        self.tables = 0
        self.plain = True

    @override
    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        if tag in CELLS or tag == "tr":
            self._closed()
        if tag == "table":
            self.tables += 1
            self.plain &= self.tables == 1
        elif tag == "tr":
            self.rows.append([])
        elif tag in CELLS:
            spanned = any(name in SPANS and value != ONE for name, value in attrs)
            self.plain &= bool(self.rows) and not spanned
            self.cell = []
        elif tag == "br" and self.cell is not None:
            self.cell.append(" ")

    @override
    def handle_endtag(self, tag: str) -> None:
        if tag in CELLS or tag == "table":
            self._closed()

    @override
    def handle_data(self, data: str) -> None:
        if self.cell is not None:
            self.cell.append(data)
        else:
            self.plain &= not data.strip()

    def _closed(self) -> None:
        if self.cell is not None and self.rows:
            self.rows[-1].append(" ".join("".join(self.cell).split()))
        self.cell = None


def _row(cells: list[str]) -> str:
    return "| " + " | ".join(cell.replace("|", "\\|") for cell in cells) + " |"


def _markdown(table: str) -> str | None:
    grid = _Grid()
    grid.feed(table)
    grid.close()
    widths = {len(row) for row in grid.rows}
    if not grid.plain or len(widths) != 1 or 0 in widths:
        return None
    head, *body = grid.rows
    return LINE.join([_row(head), "|" + " --- |" * len(head), *map(_row, body)])


def _turned(found: re.Match[str]) -> str:
    markdown = _markdown(found.group())
    if markdown is None:
        return found.group()
    text, start, end = found.string, found.start(), found.end()
    before = LINE if start and text[start - 1] != LINE else ""
    after = LINE if end < len(text) and text[end] != LINE else ""
    return before + markdown + after


def markdown_tables(text: str) -> str:
    return TABLE.sub(_turned, text)
