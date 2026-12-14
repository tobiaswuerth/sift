from pathlib import Path
from typing import NamedTuple

import pytest

from sift.api.collections import AddCollection
from sift.api.embedding import EmbedCollections
from sift.api.events import Advanced, Event, Phase, PhaseDone, PhaseStarted, Reporter
from sift.api.indexing import IndexCollections
from sift.api.search import SearchKeywords
from sift.app.collections import add
from sift.app.embedding import Embedding, embed
from sift.app.filing import Limits
from sift.app.indexing import index
from sift.app.search import search
from sift.storage.catalog import known_collections
from sift.storage.database import Batches, reading, rows, run, writing
from sift.storage.store import connected
from tests.files import write
from tests.homes import quiet
from tests.later import LATER
from tests.models import Hashed

WORDS = ("alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta")
QUERIES = ("alpha", "beta gamma", '"alpha beta"', "gamma OR delta", "alpha NOT beta", "eps*", "zeta eta alpha")
NOTES = 40
A_FEW = Batches(chunks_a_segment=7)
A_FEW_AT_A_TIME = Limits(batches=A_FEW)


class Placed(NamedTuple):
    id: int
    place: int


@pytest.fixture
def home(tmp_path: Path) -> Path:
    root = tmp_path / "notes"
    for n in range(NOTES):
        said = " ".join(WORDS[(n * step + step) % len(WORDS)] for step in range(1 + n % 9))
        write(root / f"n{n:02}.md", f"# Note {n}\n\n{said}\n")
    home = tmp_path / "home"
    add(home, AddCollection(str(root)))
    return home


def found(home: Path) -> list[list[tuple[str, str, float]]]:
    return [
        [(hit.id, hit.lines, hit.score) for hit in search(home, SearchKeywords(query, k=NOTES)).hits]
        for query in QUERIES
    ]


def placed(home: Path) -> list[Placed]:
    (one,) = known_collections(home)
    with connected(one.store, one.id) as connection, reading(connection) as transaction:
        return rows(transaction, Placed, "SELECT id, place FROM chunks ORDER BY place")


def indexed(home: Path) -> list[Event]:
    said: list[Event] = []
    index(home, IndexCollections(), said.append, readers=LATER)
    return said


def embedded(home: Path, report: Reporter = quiet, batches: Batches = A_FEW) -> list[Event]:
    said: list[Event] = []

    def told(event: Event) -> None:
        said.append(event)
        report(event)

    embed(home, EmbedCollections(), told, Hashed(), Embedding(batches=batches))
    return said


def test_an_embed_orders_its_store_by_topic_once_its_chunks_got_codes_and_finds_what_it_found(home: Path) -> None:
    assert PhaseStarted(Phase.ORDER, None) not in indexed(home)
    before, unordered = found(home), placed(home)
    assert all(each.place == each.id for each in unordered)
    said = embedded(home)
    start = said.index(PhaseStarted(Phase.ORDER, None))
    assert next(each for each in said[start:] if isinstance(each, PhaseDone)) == PhaseDone(len(unordered))
    assert PhaseStarted(Phase.REMAKE, len(unordered)) in said[start:]
    ordered = placed(home)
    assert [each.id for each in ordered] != sorted(each.id for each in ordered)
    assert min(each.place for each in ordered) > max(each.place for each in unordered)
    assert found(home) == before
    assert PhaseStarted(Phase.ORDER, None) not in indexed(home)
    assert PhaseStarted(Phase.ORDER, None) not in embedded(home)
    assert placed(home) == ordered


def due_again(home: Path) -> None:
    (one,) = known_collections(home)
    with connected(one.store, one.id) as connection, writing(connection) as transaction:
        run(transaction, "UPDATE counts SET ordered_at = 0")


def test_an_index_orders_a_store_an_older_sift_left_due(home: Path) -> None:
    indexed(home)
    embedded(home)
    before = found(home)
    due_again(home)
    said = indexed(home)
    assert PhaseStarted(Phase.ORDER, None) in said
    assert found(home) == before


def test_a_store_whose_keywords_are_stale_when_its_order_is_due_is_remade_once(home: Path) -> None:
    indexed(home)
    before = found(home)
    embedded(home)
    due_again(home)
    (one,) = known_collections(home)
    with connected(one.store, one.id) as connection, writing(connection) as transaction:
        run(transaction, "UPDATE meta SET value = 'older' WHERE key = 'keyword_fingerprint'")
    phases = [event.phase for event in indexed(home) if isinstance(event, PhaseStarted)]
    assert phases[:2] == [Phase.ORDER, Phase.REMAKE]
    assert phases.count(Phase.REMAKE) == 1
    assert found(home) == before


def test_a_search_finds_what_it_found_at_every_step_of_an_order_and_after_it(home: Path) -> None:
    indexed(home)
    before, unordered = found(home), placed(home)
    steps: list[tuple[Event, bool]] = []
    embedded(home, lambda event: steps.append((event, found(home) == before)))
    assert sum(isinstance(event, Advanced) for event, _ in steps) > NOTES // 7
    assert all(same for _, same in steps)
    assert placed(home) != unordered
    assert found(home) == before


def test_an_order_stopped_midway_leaves_the_store_searched_as_before_and_the_next_index_finishes_it(
    home: Path,
) -> None:
    indexed(home)
    before, unordered = found(home), placed(home)
    phases: list[Phase] = []

    def stopped_at_the_second_step(event: Event) -> None:
        if isinstance(event, PhaseStarted):
            phases.append(event.phase)
        if phases[-1:] == [Phase.REMAKE] and event == Advanced(14):
            raise KeyboardInterrupt

    with pytest.raises(KeyboardInterrupt):
        embedded(home, stopped_at_the_second_step)
    assert (found(home), placed(home)) == (before, unordered)
    said: list[Event] = []
    index(home, IndexCollections(), said.append, A_FEW_AT_A_TIME, LATER)
    assert PhaseStarted(Phase.ORDER, None) not in said
    assert PhaseStarted(Phase.REMAKE, len(unordered) - 14) in said
    assert min(each.place for each in placed(home)) > max(each.place for each in unordered)
    assert found(home) == before
    assert PhaseStarted(Phase.REMAKE, 0) not in indexed(home)
