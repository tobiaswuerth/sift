from pathlib import Path

import pytest
from hypothesis import given
from hypothesis import strategies as st

from sift.api.collections import TitleFrom
from sift.ingest.feed import MOST_LOOKED_AHEAD, BeingRead, Feed
from sift.ingest.readers import ToRead
from tests.examples import few

MOST = 20


def sized(*sizes: int) -> Feed[ToRead]:
    return Feed(
        enumerate(ToRead(Path(f"f{at}.pdf"), size, 1 << 20, None, TitleFrom.HEADING) for at, size in enumerate(sizes))
    )


def given_at(feed: Feed[ToRead], reading: list[BeingRead]) -> tuple[int, bool] | None:
    found = feed.given(reading, MOST)
    return None if found is None else (found[0], found[2])


def test_files_that_fit_pass_a_larger_one_that_waits_for_room() -> None:
    feed = sized(10, 30, 5, 5, 1)
    assert given_at(feed, []) == (0, False)
    assert given_at(feed, [BeingRead(10, passing=False)]) == (2, True)
    assert given_at(feed, [BeingRead(10, passing=False), BeingRead(5, passing=True)]) == (3, True)
    assert (
        given_at(feed, [BeingRead(10, passing=False), BeingRead(5, passing=True), BeingRead(5, passing=True)]) is None
    )


def test_a_file_waiting_for_room_is_passed_only_while_files_it_waited_for_are_read() -> None:
    feed = sized(10, 30, 5, 5)
    assert given_at(feed, []) == (0, False)
    assert given_at(feed, [BeingRead(10, passing=False)]) == (2, True)
    assert given_at(feed, [BeingRead(5, passing=True)]) is None
    assert given_at(feed, []) == (1, False)
    assert given_at(feed, [BeingRead(30, passing=False)]) is None
    assert given_at(feed, []) == (3, False)


def test_a_file_that_fits_passes_every_file_before_it_waiting_for_room() -> None:
    feed = sized(10, 30, 25, 5, 18)
    assert given_at(feed, []) == (0, False)
    assert given_at(feed, [BeingRead(10, passing=False)]) == (3, True)
    assert given_at(feed, [BeingRead(10, passing=False), BeingRead(5, passing=True)]) is None
    assert given_at(feed, [BeingRead(5, passing=True)]) is None
    assert given_at(feed, []) == (1, False)


@pytest.mark.parametrize(
    "waiting, found", [(MOST_LOOKED_AHEAD - 1, (MOST_LOOKED_AHEAD, True)), (MOST_LOOKED_AHEAD, None)]
)
def test_a_file_passes_those_waiting_for_room_only_as_far_ahead_as_the_feed_looks(
    waiting: int, found: tuple[int, bool] | None
) -> None:
    feed = sized(10, *[30] * waiting, 5)
    assert given_at(feed, []) == (0, False)
    assert given_at(feed, [BeingRead(10, passing=False)]) == found


def test_a_file_of_no_bytes_is_not_nothing_being_read() -> None:
    feed = sized(0, 30)
    assert given_at(feed, []) == (0, False)
    assert given_at(feed, [BeingRead(0, passing=False)]) is None


def _handed(feed: Feed[ToRead], reading: list[tuple[int, BeingRead]], handed: list[int]) -> bool:
    held = [each for _, each in reading]
    found = feed.given(held, MOST)
    assert found is None or not found[2] or any(not each.passing for each in held)
    if found is not None:
        reading.append((found[0], BeingRead(found[1].size, passing=found[2])))
        handed.append(found[0])
    return found is not None


@few(60)
@given(
    st.lists(st.integers(0, 3 * MOST), max_size=12),
    st.lists(st.tuples(st.booleans(), st.integers(0, 11)), max_size=60),
)
def test_every_file_is_given_once_within_the_bytes_held_unless_alone(
    sizes: list[int], steps: list[tuple[bool, int]]
) -> None:
    feed, reading, handed = sized(*sizes), list[tuple[int, BeingRead]](), list[int]()
    for gives, which in [*steps, *[(False, 0)] * (2 * len(sizes))]:
        if not (gives and _handed(feed, reading, handed)) and reading:
            del reading[which % len(reading)]
        elif not reading:
            _ = _handed(feed, reading, handed)
        held = [each.size for _, each in reading]
        assert len(held) <= 1 or sum(held) <= MOST
    assert sorted(handed) == list(range(len(sizes)))
