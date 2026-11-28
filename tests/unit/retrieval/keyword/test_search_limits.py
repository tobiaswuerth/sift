from dataclasses import dataclass
from typing import TYPE_CHECKING, NamedTuple, cast

import numpy as np
import pytest
from hypothesis import given

from sift.api.errors import InvalidRequestError
from sift.domain.arrays import Ids, Mask, floats, ints
from sift.domain.codec.shape import Shape
from sift.domain.errors import DamagedError
from sift.domain.query.expressions import And, Or, Phrase, Prefix, Term
from sift.domain.rank.best import Best
from sift.retrieval.keyword.lists import Opened, PostingArrays, Ranged, opened, stored
from sift.retrieval.keyword.search import Prepared, Tuning, planned, prepared, query_of, searched
from sift.storage.database import rows
from tests.coded_lists import block, pack, packed, ranges
from tests.examples import few
from tests.keyword_searches import (
    SEEDS,
    Draws,
    collections,
    prose,
    search,
)


class Pack(NamedTuple):
    lists: bytes
    places: bytes


class Block(NamedTuple):
    segment: int
    term: str
    number: int
    postings: bytes


if TYPE_CHECKING:
    from tests.keyword_stores import Round


@pytest.mark.parametrize(
    "sql, damage",
    [
        ("DELETE FROM keyword_blocks WHERE ? IS NOT NULL", "a block of postings is missing"),
        ("UPDATE keyword_blocks SET postings = ?", "where its ranges place"),
    ],
)
def test_a_block_missing_or_of_another_size_than_its_ranges_say_is_damage(sql: str, damage: str) -> None:
    three = block([1, 2, 3], [1, 1, 1])
    with collections([[prose(Draws(np.random.default_rng(7)), 60)]]) as (stores, _):
        (store,) = stores
        assert any(isinstance(held, Ranged) for held in stored(store, ["w0"])["w0"])
        store.transaction.connection.execute(sql, (three,))
        with pytest.raises(DamagedError, match=damage):
            search(stores, Term("w0"), 10)


def test_the_lengths_of_passages_gone_from_the_keyword_index_are_damage() -> None:
    with collections([[prose(Draws(np.random.default_rng(7)), 60)]]) as (stores, _):
        stores[0].transaction.connection.execute("DELETE FROM keyword_lengths")
        with pytest.raises(DamagedError, match="the lengths of some chunks are missing from the keyword index"):
            search(stores, Term("w0"), 10)


def test_the_positions_of_a_short_list_gone_since_the_list_was_read_are_damage() -> None:
    notes: Round = {f"n{n}.md": ("", "N", "alpha beta" if n < 2 else "filler") for n in range(6)}
    with collections([[notes]]) as (stores, _):
        (store,) = stores
        plan = planned(store, Phrase(("alpha", "beta")))
        store.transaction.connection.execute("DELETE FROM keyword_packs")
        with pytest.raises(DamagedError, match="a list of positions is missing from the keyword index"):
            prepared(plan)


def test_a_long_list_whose_ranges_are_gone_is_damage() -> None:
    with collections([[prose(Draws(np.random.default_rng(7)), 60)]]) as (stores, _):
        (store,) = stores
        assert any(isinstance(held, Ranged) for held in stored(store, ["w0"])["w0"])
        store.transaction.connection.execute("DELETE FROM keyword_ranges")
        with pytest.raises(DamagedError, match="the ranges of a long list are missing"):
            search(stores, Term("w0"), 10)


@pytest.mark.parametrize("place", [0, 1 << 40])
def test_ranges_outside_their_segment_are_damage(place: int) -> None:
    far = ranges([place], [1], [0])
    with collections([[prose(Draws(np.random.default_rng(7)), 60)]]) as (stores, _):
        (store,) = stores
        store.transaction.connection.execute("UPDATE keyword_ranges SET ranges = ?", (far,))
        with pytest.raises(DamagedError, match="outside its segment"):
            search(stores, Term("w0"), 10)


@dataclass(frozen=True, slots=True)
class Raising:
    error: Exception

    def documents(self, documents: Ids) -> Mask:
        assert documents.size > 0
        raise self.error

    def expired(self) -> bool:
        raise self.error


def test_an_error_raised_in_what_a_search_asks_of_its_caller_comes_back_as_it_was() -> None:
    raising = Raising(ValueError("a sift bug"))
    with collections([[prose(Draws(np.random.default_rng(7)), 300)]]) as (stores, _):
        (store,) = stores
        filtered, held = prepared(planned(store, Term("w0")), allowed=raising), prepared(planned(store, Term("w0")))
        query = query_of(Term("w0"), [held])
        assert query is not None
        with pytest.raises(ValueError, match="a sift bug") as allowing:
            searched(filtered, query, Best(50), Tuning(first_batch=1))
        with pytest.raises(ValueError, match="a sift bug") as timing:
            searched(held, query, Best(50), Tuning(first_batch=1), expired=raising.expired)
    assert allowing.value is timing.value is raising.error


@few(1)
@given(seed=SEEDS)
def test_a_search_out_of_time_returns_the_best_it_found_scored_exactly(seed: int) -> None:
    rng = Draws(np.random.default_rng(seed))
    with collections([[prose(rng, 300)]]) as (stores, _):
        (store,) = stores
        held = prepared(planned(store, Term("w0")))
        query = query_of(Term("w0"), [held])
        assert query is not None
        exact = searched(held, query, Best(50), Tuning(first_batch=1))
        cut = searched(held, query, Best(50), Tuning(first_batch=1), expired=lambda: True)
        assert (exact.cut, cut.cut) == (False, True)
        assert 0 < len(cut.best.chunks) <= len(exact.best.chunks)
        scores = dict(zip(ints(exact.best.chunks), floats(exact.best.scores), strict=True))
        everything = {int(each.chunk): each.score for each in search(stores, Term("w0"), 10_000)}
        assert all(
            everything[chunk] == score
            for chunk, score in zip(ints(cut.best.chunks), floats(cut.best.scores), strict=True)
        )
        assert scores == {chunk: everything[chunk] for chunk in scores}


def test_a_prefix_of_words_in_more_passages_than_a_search_reads_is_refused() -> None:
    with collections([[prose(Draws(np.random.default_rng(7)), 40)]]) as (stores, _):
        assert search(stores, Prefix("w1"), 10, tuning=Tuning(most_read=10**6))
        refusal = r"w1\* reads [\d,]+ passages, more than the 5 a search reads"
        with pytest.raises(InvalidRequestError, match=refusal) as refused:
            search(stores, Prefix("w1"), 10, tuning=Tuning(most_read=5))
        assert refused.value.remedy == "write more of the word before the *"


def test_the_gone_chunks_of_a_segment_are_read_only_when_a_search_reads_that_segment() -> None:
    first: Round = {f"n{n}.md": ("", "N", "w1") for n in range(4)}
    with collections([[first, {"m.md": ("", "M", "w2")}, {"n0.md": None}]]) as (stores, _):
        (store,) = stores
        assert len(store.segments) == 2
        assert len(search(stores, Term("w2"), 10)) == 1
        assert [len(each.values) for each in store.dead.values()] == [0]
        assert len(search(stores, Term("w1"), 10)) == 3
        assert sorted(len(each.values) for each in store.dead.values()) == [0, 1]


def test_segments_that_overlap_are_damage() -> None:
    with collections([[{"a.md": ("", "A", "w1")}, {"b.md": ("", "B", "w1")}]]) as (stores, _):
        connection = stores[0].transaction.connection
        connection.execute(
            "UPDATE keyword_segments SET last = last + 1 WHERE first = (SELECT min(first) FROM keyword_segments)"
        )
        with pytest.raises(DamagedError, match="overlap"):
            opened(stores[0].transaction)


def test_postings_outside_their_segment_are_damage() -> None:
    with collections([[{"a.md": ("", "A", "w1 w2 " * 3000)}]], Shape()) as (stores, _):
        connection = stores[0].transaction.connection
        connection.execute("UPDATE keyword_segments SET last = first")
        with pytest.raises(DamagedError, match="outside its segments"):
            search([opened(stores[0].transaction)], Term("w1"), 10)


def test_a_search_out_of_time_goes_on_until_it_found_any() -> None:
    apart: Round = {"a0.md": ("", "A", "w1 w1 w1 w1"), "a1.md": ("", "A", "w2 w2 w2 w2")}
    fillers: Round = {f"f{n}.md": ("", "F", "zz") for n in range(6)}
    together: Round = {"b.md": ("", "B", "w1 w2")}
    with collections([[apart, fillers, together]]) as (stores, _):
        (store,) = stores
        both = And((Term("w1"), Term("w2")))
        held = prepared(planned(store, both))
        query = query_of(both, [held])
        assert query is not None
        found = searched(held, query, Best(5), Tuning(first_batch=1), expired=lambda: True)
        assert len(found.best.chunks) == 1


def test_every_store_scores_its_best_ranges_though_time_is_out() -> None:
    weak: Round = {"a.md": ("", "A", "w1 " + "zz " * 50)}
    strong: Round = {"b.md": ("", "B", "w1 w1 w1")}
    with collections([[weak], [strong]]) as (stores, _):
        each = [prepared(planned(store, Term("w1"))) for store in stores]
        query = query_of(Term("w1"), each)
        assert query is not None
        first = searched(each[0], query, Best(1), Tuning(first_batch=1))
        second = searched(each[1], query, first.best, Tuning(first_batch=1), expired=lambda: True)
        assert ints(second.best.chunks) != ints(first.best.chunks)


def test_a_phrase_of_words_in_more_passages_than_a_search_reads_is_refused() -> None:
    notes: Round = {f"n{n}.md": ("", "N", "of the w1" if n < 2 else "of w2") for n in range(4)}
    with collections([[notes]]) as (stores, _):
        assert len(search(stores, Phrase(("of", "the")), 10, tuning=Tuning(most_read=5))) == 2
        with pytest.raises(InvalidRequestError, match='"of the" reads 5 passages, more than the 4') as refused:
            search(stores, Phrase(("of", "the")), 10, tuning=Tuning(most_read=4))
        assert refused.value.remedy == "add a rarer word to the phrase, or search its words without quotes"


def test_a_phrase_is_held_to_its_rarest_word_and_to_the_others_where_that_one_occurs() -> None:
    notes: Round = {f"n{n:02}.md": ("", "N", "of the w1" if n == 20 else "of the") for n in range(40)}
    with collections([[notes]]) as (stores, _):
        with pytest.raises(InvalidRequestError, match='"of the" reads 80 passages, more than the 20'):
            search(stores, Phrase(("of", "the")), 10, tuning=Tuning(most_read=20))
        assert len(search(stores, Phrase(("of", "the", "w1")), 10, tuning=Tuning(most_read=9))) == 1
        with pytest.raises(InvalidRequestError, match='"of the w1" reads 9 passages, more than the 8'):
            search(stores, Phrase(("of", "the", "w1")), 10, tuning=Tuning(most_read=8))


def test_a_phrase_with_a_word_no_passage_holds_reads_nothing() -> None:
    notes: Round = {f"n{n:02}.md": ("", "N", "of the") for n in range(40)}
    with collections([[notes]]) as (stores, _):
        assert search(stores, Phrase(("of", "the", "w1")), 10, tuning=Tuning(most_read=0)) == ()


def test_a_word_counted_gone_more_often_than_its_lists_hold_is_damage_to_a_search() -> None:
    with collections([[{"a.md": ("", "A", "w1 w2")}]]) as (stores, _):
        (store,) = stores
        store.transaction.connection.execute(
            "INSERT INTO keyword_gone(term, segment, chunks) SELECT 'w1', id, 5 FROM keyword_segments"
        )
        with pytest.raises(DamagedError, match="counted gone"):
            search(stores, Term("w1"), 10)


def test_the_lists_of_a_prefix_are_read_by_its_bounds_and_not_word_by_word() -> None:
    notes: Round = {"a.md": ("", "A", "w1 w10 w11"), "b.md": ("", "B", "w12 w2")}
    with collections([[notes]]) as (stores, _):
        (store,) = stores
        statements: list[str] = []
        store.transaction.connection.set_trace_callback(statements.append)
        found = search(stores, Prefix("w1"), 10)
        store.transaction.connection.set_trace_callback(None)
    named = [word for word in ("w10", "w11") if any(word in each for each in statements)]
    assert (len(found), named, sum("keyword_packs" in each for each in statements) > 0) == (2, [], True)


def test_a_prefix_of_more_words_than_a_search_expands_is_refused() -> None:
    notes: Round = {"a.md": ("", "A", "w1 w10 w11"), "b.md": ("", "B", "w12")}
    with collections([[notes]]) as (stores, _):
        assert len(search(stores, Prefix("w1"), 10, tuning=Tuning(most_expansions=4))) == 2
        refusal = r"w1\* stands for at least 4 words, more than the 3 a search expands"
        with pytest.raises(InvalidRequestError, match=refusal) as refused:
            search(stores, Prefix("w1"), 10, tuning=Tuning(most_expansions=3))
        assert refused.value.remedy == "write more of the word before the *"


def test_the_prefixes_of_a_query_are_held_together_to_what_a_search_expands() -> None:
    notes: Round = {"a.md": ("", "A", "w1 w10 w20 w21")}
    with collections([[notes], [notes]]) as (stores, _):
        either = Or((Prefix("w1"), Prefix("w2")))
        assert search(stores, either, 10, tuning=Tuning(most_expansions=8))
        refusal = r"w1\* stands for 4 words; with the rest of the query, 8 words, more than the 7"
        with pytest.raises(InvalidRequestError, match=refusal):
            search(stores, either, 10, tuning=Tuning(most_expansions=7))


def test_the_prefixes_and_phrases_of_a_query_are_held_to_what_a_search_reads_together() -> None:
    notes: Round = {"a.md": ("", "A", "w1 w20"), "b.md": ("", "B", "w11 w2"), "c.md": ("", "C", "w12")}
    with collections([[notes], [notes]]) as (stores, _):
        either = Or((Prefix("w1"), Prefix("w2")))
        assert search(stores, either, 10, tuning=Tuning(most_read=10))
        refusal = r"w1\* reads 6 passages; with the rest of the query, 10 passages, more than the 9"
        with pytest.raises(InvalidRequestError, match=refusal) as refused:
            search(stores, either, 10, tuning=Tuning(most_read=9))
        assert refused.value.remedy == "write more of the word before the *, or search fewer collections"


def test_a_prefix_of_words_in_as_many_passages_as_a_search_reads_is_read() -> None:
    with collections([[{"a.md": ("", "A", "w1 w10"), "b.md": ("", "B", "w11")}]]) as (stores, _):
        assert len(search(stores, Prefix("w1"), 10, tuning=Tuning(most_read=3))) == 2
        with pytest.raises(InvalidRequestError, match=r"w1\* reads 3 passages, more than the 2"):
            search(stores, Prefix("w1"), 10, tuning=Tuning(most_read=2))


def test_a_prefix_is_held_to_the_passages_its_words_occur_in_not_to_its_words() -> None:
    with collections([[{"a.md": ("", "A", "w1"), "b.md": ("", "B", "w1"), "c.md": ("", "C", "w1")}]]) as (stores, _):
        assert len(search(stores, Prefix("w1"), 10, tuning=Tuning(most_read=3))) == 3
        with pytest.raises(InvalidRequestError, match=r"w1\* reads 3 passages, more than the 2"):
            search(stores, Prefix("w1"), 10, tuning=Tuning(most_read=2))


def test_a_block_whose_postings_lie_outside_its_ranges_is_damage() -> None:
    with collections([[prose(Draws(np.random.default_rng(7)), 60)]]) as (stores, _):
        (store,) = stores
        sql = "SELECT segment, term, number, postings FROM keyword_blocks WHERE term = 'w0' ORDER BY segment, number"
        first, second, *_ = rows(store.transaction, Block, sql)
        store.transaction.connection.execute(
            "UPDATE keyword_blocks SET postings = ? WHERE segment = ? AND term = ? AND number = ?",
            (second.postings, first.segment, first.term, first.number),
        )
        with pytest.raises(DamagedError, match="outside its ranges"):
            search(stores, Term("w0"), 10_000)


def test_a_short_list_of_other_than_its_count_is_damage() -> None:
    with collections([[{"a.md": ("", "A", "w1"), "b.md": ("", "B", "w1")}]]) as (stores, _):
        (held,) = rows(stores[0].transaction, Pack, "SELECT lists, places FROM keyword_packs")
        miscounted = [(term, 3 if term == "w1" else count, coded, own) for term, count, coded, own in packed(*held)]
        stores[0].transaction.connection.execute("UPDATE keyword_packs SET lists = ?", (pack(miscounted)[0],))
        with pytest.raises(DamagedError, match="the list of 'w1' holds 2 passages, not its 3"):
            search(stores, Term("w1"), 10)


def places(made: Prepared, leaf: Prefix | Phrase) -> int:
    return len(cast("PostingArrays", made.lists[leaf])[0])


def decoded(store: Opened) -> int:
    return len(cast("dict[object, object]", store.decoded.blocks))


@pytest.mark.parametrize("leaf", [Prefix("w"), Phrase(("w0", "w1"))], ids=["prefix", "phrase"])
def test_a_search_out_of_time_while_its_prefixes_and_phrases_are_read_reads_no_more_lists_and_is_cut(
    leaf: Prefix | Phrase,
) -> None:
    with collections([[prose(Draws(np.random.default_rng(7)), 60)]]) as (stores, _):
        (store,) = stores
        made = prepared(planned(store, leaf), expired=lambda: True)
        assert (made.cut, places(made, leaf), decoded(store)) == (True, 0, 0)
        whole = prepared(planned(store, leaf))
        assert (whole.cut, places(whole, leaf) > 0) == (False, True)


@pytest.mark.parametrize(
    "leaf, asked, read",
    [(Prefix("w"), [False, False, False, True], 2), (Phrase(("x0", "x1")), [False, True], 0)],
    ids=["prefix", "phrase"],
)
def test_a_leaf_out_of_time_midway_keeps_what_it_read_where_that_is_whole(
    leaf: Prefix | Phrase, asked: list[bool], read: int
) -> None:
    notes: Round = {f"n{n}.md": ("", "N", f"w{n} x0 x1") for n in range(5)}
    with collections([[notes]]) as (stores, _):
        answers = iter(asked)
        made = prepared(planned(stores[0], leaf), expired=lambda: next(answers))
        assert (made.cut, places(made, leaf)) == (True, read)


def test_a_word_counted_in_more_passages_than_the_store_holds_is_damage() -> None:
    notes: Round = {f"n{n}.md": ("", "N", "alpha") for n in range(4)}
    with collections([[notes]]) as (stores, _):
        (store,) = stores
        store.chunks = 1
        with pytest.raises(DamagedError, match="counts a word in more passages than it holds"):
            prepared(planned(store, Term("alpha")))
