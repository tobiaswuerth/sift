from dataclasses import dataclass, field
from pathlib import Path

import pytest

from sift.api.collections import Audience
from sift.api.wire import Json
from sift.interfaces.acts.acting import Acting
from sift.interfaces.server.handled import HANDLED
from sift.interfaces.web.reader import MOST_READER_LINES, reader
from sift.interfaces.web.view import PageView
from sift.settings import Settings
from tests.homes import home_of, quiet
from tests.models import Hashed

LINES = 4_100
LONG = "# Long\n\n" + "".join(f"line {n}\n" for n in range(3, LINES + 1))


@dataclass(slots=True)
class Recording:
    acting: Acting
    asked: list[tuple[str, Json]] = field(default_factory=list[tuple[str, Json]])

    def read(self, name: str, data: Json) -> object:
        self.asked.append((name, data))
        return HANDLED[name].run(self.acting, data)

    def gets(self) -> list[Json]:
        return [data for name, data in self.asked if name == "get"]


@pytest.fixture
def reads(tmp_path: Path) -> Recording:
    home = home_of(tmp_path, {"docs/long.md": LONG, "docs/blank.md": "\n", "docs/empty.md": ""})
    return Recording(Acting(Settings(home=home, user=None, cwd=tmp_path), quiet, float, Hashed, Audience.PEOPLE))


def asked_for(id_: str, first: int, last: int) -> Json:
    return {"documents": [{"id": id_, "first_line": first, "last_line": last}], "fields": ["*"]}


def test_a_page_of_the_reader_asks_for_the_lines_of_that_page_alone(reads: Recording) -> None:
    shown = str(reader(PageView(doc="docs/long.md"), reads))
    assert reads.gets() == [asked_for("docs/long.md", 1, MOST_READER_LINES)]
    assert "lines 1 to 2,000 of 4,100" in shown


def test_the_page_after_a_click_on_later_asks_for_its_own_lines_alone(reads: Recording) -> None:
    shown = str(reader(PageView(doc="docs/long.md", at=2001), reads))
    assert reads.gets() == [asked_for("docs/long.md", 2001, 2001 + MOST_READER_LINES - 1)]
    assert "lines 2,001 to 4,000 of 4,100" in shown


def test_a_page_of_a_search_hit_starts_before_its_lines_and_asks_for_no_more(reads: Recording) -> None:
    shown = str(reader(PageView(q="line", doc="docs/long.md", lines="3000-3000"), reads))
    assert reads.gets() == [asked_for("docs/long.md", 2800, 2800 + MOST_READER_LINES - 1)]
    assert ('class="hit" id="l3000"' in shown, "<mark>line</mark>" in shown) == (True, True)


def test_a_page_asked_for_past_the_end_shows_the_last_line_after_asking_how_many_there_are(reads: Recording) -> None:
    shown = str(reader(PageView(doc="docs/long.md", at=9_999), reads))
    assert reads.gets() == [
        asked_for("docs/long.md", 9_999, 9_999 + MOST_READER_LINES - 1),
        asked_for("docs/long.md", 1, 1),
        asked_for("docs/long.md", LINES, LINES + MOST_READER_LINES - 1),
    ]
    assert ("lines 4,100 to 4,100 of 4,100" in shown, ">Later</a>" in shown) == (True, False)


def test_a_document_that_holds_no_text_shows_no_lines_and_is_read_whole(reads: Recording) -> None:
    shown = str(reader(PageView(doc="docs/empty.md"), reads))
    assert reads.gets() == [
        asked_for("docs/empty.md", 1, MOST_READER_LINES),
        asked_for("docs/empty.md", 1, 1),
        {"documents": [{"id": "docs/empty.md"}], "fields": ["*"]},
    ]
    assert ('class="text"' in shown, "lines " in shown, 'class="error"' in shown) == (True, False, False)


def test_a_document_shorter_than_a_page_is_shown_whole_without_a_part_line(reads: Recording) -> None:
    shown = str(reader(PageView(doc="docs/blank.md"), reads))
    assert reads.gets() == [asked_for("docs/blank.md", 1, MOST_READER_LINES)]
    assert ('<span class="n">1</span>' in shown, "lines " in shown) == (True, False)


def test_a_document_that_is_unknown_is_refused_after_one_request(reads: Recording) -> None:
    shown = str(reader(PageView(doc="docs/none.md"), reads))
    assert (len(reads.gets()), 'class="error"' in shown) == (1, True)
