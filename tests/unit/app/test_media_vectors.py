from pathlib import Path

from sift.api.embedding import EmbedCollections, Embedded
from sift.api.events import Advanced, Event, Noted, Phase, PhaseDone, PhaseStarted
from sift.api.ids import ChunkId
from sift.app.embedding import embed
from sift.app.media_vectors import read_again_as_text, taken_as_media
from sift.storage.catalog import known_collections
from sift.storage.database import run, writing
from sift.storage.store import connected
from sift.storage.vector_meta import READ_AS_TEXT_KEY
from sift.storage.vectors import Pending
from tests.homes import home_of
from tests.models import Hashed

NOTES = {
    "notes/link.md": "https://example.invalid/logo.png\n",
    "notes/plain.md": "# Plain\n\nWords about robots.\n",
}


def as_an_older_sift_left_it(home: Path) -> None:
    (one,) = known_collections(home)
    with connected(one.store, one.id) as connection, writing(connection) as transaction:
        run(transaction, "DELETE FROM meta WHERE key = ?", (READ_AS_TEXT_KEY,))


def test_a_store_an_older_sift_embedded_has_its_media_shaped_passages_embedded_again_once(tmp_path: Path) -> None:
    home = home_of(tmp_path, NOTES)
    fresh: list[Event] = []
    first = embed(home, EmbedCollections(), fresh.append, Hashed())
    assert first.collections[0].outcome == Embedded(2, 0)
    assert not [event for event in fresh if isinstance(event, PhaseStarted) and event.phase is Phase.CHECK]
    assert not [event for event in fresh if isinstance(event, Noted) and "as text" in event.text]
    as_an_older_sift_left_it(home)
    said: list[Event] = []
    again = embed(home, EmbedCollections(), said.append, Hashed())
    assert again.collections[0].outcome == Embedded(1, 0)
    scanned = [event for event in said if isinstance(event, PhaseStarted) and event.phase is Phase.CHECK]
    assert scanned == [PhaseStarted(Phase.CHECK, 2)]
    start = said.index(PhaseStarted(Phase.CHECK, 2))
    assert next(event for event in said[start:] if isinstance(event, PhaseDone)) == PhaseDone(2)
    notes = [event.text for event in said if isinstance(event, Noted)]
    assert any("1 passage" in text and "as text" in text for text in notes), notes
    later: list[Event] = []
    assert embed(home, EmbedCollections(), later.append, Hashed()).collections[0].outcome == Embedded(0, 0)
    assert not [event for event in later if isinstance(event, PhaseStarted) and event.phase is Phase.CHECK]


def test_the_scan_reads_an_older_stores_passages_a_batch_at_a_time(tmp_path: Path) -> None:
    home = home_of(tmp_path, NOTES)
    _ = embed(home, EmbedCollections(), list[Event]().append, Hashed())
    as_an_older_sift_left_it(home)
    said: list[Event] = []
    (one,) = known_collections(home)
    with connected(one.store, one.id) as connection:
        assert read_again_as_text(connection, said.append, read_at_once=1) == 1
    assert [event for event in said if isinstance(event, Advanced)] == [Advanced(1), Advanced(2)]


def test_a_passage_is_judged_by_the_text_the_model_was_given_with_its_title() -> None:
    link = "https://example.invalid/logo.png"
    assert taken_as_media(Pending(ChunkId(1), "Pictures", link, first=True))
    assert not taken_as_media(Pending(ChunkId(2), "Pictures", link, first=False))
