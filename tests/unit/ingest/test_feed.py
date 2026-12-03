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


def given_at(feed: Feed[ToRead], reading: list[BeingRead]) -> tuple[int, int | None] | None:
    found = feed.given(reading, MOST)
    return None if found is None else (found[0], found[2])


def test_files_that_fit_pass_one_waiting_for_room_within_the_room_it_leaves() -> None:
    feed = sized(10, 15, 3, 3, 1)
    assert given_at(feed, []) == (0, None)
    assert given_at(feed, [BeingRead(10, None)]) == (2, 1)
    assert given_at(feed, [BeingRead(10, None), BeingRead(3, 1)]) == (4, 1)
    assert given_at(feed, [BeingRead(10, None), BeingRead(3, 1), BeingRead(1, 1)]) is None


def test_a_file_waiting_for_room_starts_as_soon_as_the_files_before_it_end() -> None:
    feed = sized(10, 15, 3, 3)
    assert given_at(feed, []) == (0, None)
    assert given_at(feed, [BeingRead(10, None)]) == (2, 1)
    assert given_at(feed, [BeingRead(3, 1)]) == (1, None)
    assert given_at(feed, [BeingRead(3, 1), BeingRead(15, None)]) is None
    assert given_at(feed, [BeingRead(15, None)]) == (3, None)


def test_a_file_that_would_hold_back_one_waiting_for_room_does_not_pass_it() -> None:
    feed = sized(10, 15, 10, 1)
    assert given_at(feed, []) == (0, None)
    assert given_at(feed, [BeingRead(10, None)]) == (3, 1)
    assert given_at(feed, [BeingRead(10, None), BeingRead(1, 1)]) is None


def test_files_that_passed_one_now_read_are_files_the_next_waiting_for_room_waits_for() -> None:
    feed = sized(10, 15, 18, 3, 1)
    assert given_at(feed, []) == (0, None)
    assert given_at(feed, [BeingRead(10, None)]) == (3, 1)
    assert given_at(feed, [BeingRead(3, 1)]) == (1, None)
    assert given_at(feed, [BeingRead(3, 1), BeingRead(15, None)]) == (4, 2)
    assert given_at(feed, [BeingRead(1, 2)]) == (2, None)


def test_no_file_passes_one_larger_than_the_room_which_is_read_alone() -> None:
    feed = sized(10, 30, 5)
    assert given_at(feed, []) == (0, None)
    assert given_at(feed, [BeingRead(10, None)]) is None
    assert given_at(feed, []) == (1, None)
    assert given_at(feed, [BeingRead(30, None)]) is None
    assert given_at(feed, []) == (2, None)


@pytest.mark.parametrize("waiting, found", [(MOST_LOOKED_AHEAD - 1, (MOST_LOOKED_AHEAD, 1)), (MOST_LOOKED_AHEAD, None)])
def test_a_file_passes_those_waiting_for_room_only_as_far_ahead_as_the_feed_looks(
    waiting: int, found: tuple[int, int | None] | None
) -> None:
    feed = sized(10, *[15] * waiting, 5)
    assert given_at(feed, []) == (0, None)
    assert given_at(feed, [BeingRead(10, None)]) == found


def test_a_file_of_no_bytes_is_not_nothing_being_read() -> None:
    feed = sized(0, 30)
    assert given_at(feed, []) == (0, None)
    assert given_at(feed, [BeingRead(0, None)]) is None


def test_the_files_read_together_are_the_next_and_those_that_pass_it_in_the_room_left_beside_the_files_read() -> None:
    assert sized(15, 15, 15, 1, 1, 1, 1, 1, 1).together([], 9, MOST) == 6
    assert sized(15, 3, 15, 30, 2).together([], 5, MOST) == 3
    assert sized(15, 3, 15, 30, 2).together([], 2, MOST) == 2
    assert sized(15, 15, 1, 1, 1).together([BeingRead(3, None)], 5, MOST) == 3
    assert sized(15, 6).together([BeingRead(15, None)], 2, MOST) == 0
    assert sized(30, 1).together([], 2, MOST) == 1
    assert sized().together([], 3, MOST) == 0


def test_counting_the_files_read_together_gives_none_and_describes_no_more_files_than_giving_them() -> None:
    feed = sized(15, 15, 1, 1)
    assert (feed.together([], 1, MOST), len(feed.waiting)) == (1, 1)
    assert (feed.together([], 3, MOST), len(feed.waiting)) == (3, 4)
    assert given_at(feed, []) == (0, None)


@few(60)
@given(
    st.lists(st.integers(0, 3 * MOST), max_size=12),
    st.lists(st.tuples(st.integers(0, MOST), st.sampled_from([None, 0, 1])), max_size=3),
    st.integers(0, 12),
)
def test_the_files_read_together_are_as_many_as_would_be_given_one_after_another(
    sizes: list[int], held: list[tuple[int, int | None]], count: int
) -> None:
    reading = [BeingRead(size, passed) for size, passed in held]
    feed, given_one_by_one = sized(*sizes), list[BeingRead]()
    together = feed.together(reading, count, MOST)
    while len(given_one_by_one) < count and (found := feed.given([*reading, *given_one_by_one], MOST)) is not None:
        given_one_by_one.append(BeingRead(found[1].size, found[2]))
    assert together == len(given_one_by_one)


def _handed(feed: Feed[ToRead], reading: list[tuple[int, BeingRead]], handed: list[int]) -> bool:
    held = [each for _, each in reading]
    found = feed.given(held, MOST)
    waits = found is None or found[2] is not None
    assert not (waits and feed.waiting) or any(each.passed != feed.waiting[0][0] for each in held)
    if found is not None:
        reading.append((found[0], BeingRead(found[1].size, found[2])))
        handed.append(found[0])
    return found is not None


@few(60)
@given(
    st.lists(st.integers(0, 3 * MOST), max_size=12),
    st.lists(st.tuples(st.booleans(), st.integers(0, 11)), max_size=60),
)
def test_every_file_is_given_once_within_the_bytes_held_unless_alone_and_waits_for_no_file_that_passed_it(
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


def test_a_file_goes_back_once_for_never_having_begun_and_behind_the_files_looked_at_once_for_a_hang() -> None:
    feed = sized(1, 1, 1)
    assert feed.ahead(2) == 2
    first = feed.given([], MOST)
    assert first is not None
    at, asked, _ = first
    assert (feed.back(at, asked), [each for each, _ in feed.waiting]) == (True, [0, 1])
    assert feed.given([], MOST) == (0, asked, None)
    assert (feed.behind(at, asked), [each for each, _ in feed.waiting]) == (True, [1, 0])
    assert [feed.back(at, asked), feed.behind(at, asked), at in feed.hung] == [False, False, True]
