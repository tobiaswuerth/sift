import re
import sqlite3
from collections.abc import Sequence
from contextlib import closing
from itertools import combinations
from typing import cast

import numpy as np
import pytest
from hypothesis import assume, given
from hypothesis import strategies as st

from sift.api.errors import InvalidRequestError
from sift.domain.arrays import Mask
from sift.domain.query.expressions import NOTHING, And, Expression, Leaf, Not, Or, Phrase, Prefix, Term, leaves
from sift.domain.query.grammar import (
    MOST_DEPTH,
    MOST_ECHOED,
    MOST_QUERY_CHARS,
    MOST_SPELLED_LENGTH,
    MOST_WORDS,
    parsed,
    relaxed,
    words_in,
)
from sift.domain.text.tokens import tokens
from tests.examples import few
from tests.keyword_searches import held_by

DASH = "\N{EN DASH}"
a, b, c = Term("a"), Term("b"), Term("c")
LEAVES_NOTHING = 'a - before a "phrase" or a (group) leaves nothing out'


@pytest.mark.parametrize(
    "query, expression",
    [
        ("cancer", Term("cancer")),
        ('"cancer"', Term("cancer")),
        ("Müller naïve", And((Term("muller"), Term("naive")))),
        ("a OR b c", Or((a, And((b, c))))),
        ("a b OR c", Or((And((a, b)), c))),
        ("a NOT b c", Not(a, And((b, c)))),
        ("a NOT b NOT c", Not(Not(a, b), c)),
        ("a OR b NOT c", Or((a, Not(b, c)))),
        ("a AND b OR c", Or((And((a, b)), c))),
        ("a AND (b OR c)", And((a, Or((b, c))))),
        ("a AND b AND c", And((a, b, c))),
        ("a b AND c", And((a, b, c))),
        ("(a OR b) c", And((Or((a, b)), c))),
        ('"w1" OR "w2" OR "w3"', Or((Term("w1"), Term("w2"), Term("w3")))),
        ("a and b", And((a, Term("and"), b))),
        ("日本語", Term("日本語")),
        ('  "a"\t\nb\r', And((a, b))),
        ('"a"""', a),
        ('"retrieval augmented"', Phrase(("retrieval", "augmented"))),
        ("a_b", Phrase(("a", "b"))),
        ("first-stage", Phrase(("first", "stage"))),
        ("COVID-19 vaccine", And((Phrase(("covid", "19")), Term("vaccine")))),
        ("2301.09728", Phrase(("2301", "09728"))),
        ('w1 "First Stage"', And((Term("w1"), Phrase(("first", "stage"))))),
        ("superconduct*", Prefix("superconduct")),
        ("Straßenverkehr*", Prefix("straßenverkehr")),
        ("reinforc* learning", And((Prefix("reinforc"), Term("learning")))),
        ('"pigm*"', Term("pigm")),
        ("title: a", And((Term("title"), a))),
        ("^a", a),
        ("NEAR a", And((Term("near"), a))),
        ("a\fb", And((a, b))),
        ("a\N{NULL}b", And((a, b))),
        (f"Deep learning {DASH} a review", And((Term("deep"), Term("learning"), a, Term("review")))),
        (f'"deep" "{DASH}" "learning"', And((Term("deep"), Term("learning")))),
        ('a ""', a),
        (f"a OR {DASH}", a),
        (f"{DASH} OR a", a),
        (f"a NOT {DASH}", a),
        (f"a NOT ({DASH} {DASH})", a),
        (f"a AND ({DASH} OR b)", And((a, b))),
        (f"({DASH} AND a) OR b", b),
        (f"a {DASH} AND b", And((a, b))),
        (f"a ({DASH})", a),
        ("", NOTHING),
        ("   ", NOTHING),
        (DASH, NOTHING),
        (f"a AND {DASH}", NOTHING),
        (f"{DASH} NOT a", NOTHING),
        (f"{DASH}*", NOTHING),
        ('"dark"*', Prefix("dark")),
        ('a "b"* c', And((a, Prefix("b"), c))),
    ],
)
def test_a_query_is_read_as_fts5_reads_it_where_both_read_it(query: str, expression: Expression) -> None:
    assert parsed(query) == expression


@pytest.mark.parametrize(
    "space",
    [
        "\N{NO-BREAK SPACE}",
        "\N{IDEOGRAPHIC SPACE}",
        "\N{EM SPACE}",
        "\N{NARROW NO-BREAK SPACE}",
        "\N{LINE SEPARATOR}",
        "\N{NEXT LINE}",
    ],
)
def test_every_space_parts_words_though_fts5_reads_some_as_joining_a_phrase(space: str) -> None:
    assert parsed(f"a{space}b") == And((a, b))
    assert parsed(f'a{space}"b c"{space}') == And((a, Phrase(("b", "c"))))


def test_a_minus_apart_from_a_phrase_or_group_is_left_out_like_other_punctuation() -> None:
    assert parsed('a - "b c"') == And((a, Phrase(("b", "c"))))
    assert parsed("a - (b c)") == And((a, b, c))
    assert parsed('"a"-"b"') == And((a, b))
    assert parsed("a-(b)") == And((a, b))


def test_a_dash_between_words_is_no_word_and_one_inside_a_word_makes_a_phrase() -> None:
    assert parsed("a - b") == And((a, b))
    assert parsed('a "-b"') == And((a, b))
    assert parsed("first-stage") == Phrase(("first", "stage"))


@pytest.mark.parametrize(
    "query, problem",
    [
        ("python -java", "'-java': no word starts with -"),
        ("-5", "'-5': no word starts with -"),
        ("a OR -b*", "'-b*': no word starts with -"),
        ("python --java", "'--java': no word starts with -"),
        ('python -"java script"', LEAVES_NOTHING),
        ("python -(a b)", LEAVES_NOTHING),
        ('-"a"', LEAVES_NOTHING),
        ('python --"a"', LEAVES_NOTHING),
        ("a OR -(b)", LEAVES_NOTHING),
        ('(-"a")', LEAVES_NOTHING),
        ('a "b', "a quote is not closed"),
        ("(a", 'a "(" is not closed'),
        ("a)", 'a ")" closes nothing'),
        ("()", "parentheses hold nothing"),
        ("a ()", "parentheses hold nothing"),
        ("NOT a", "NOT needs words before and after it"),
        ("a AND", "it ends where words are missing"),
        ("a OR OR b", "OR needs words before and after it"),
        ("(a OR)", '")" where words are missing'),
        ("NEAR(a b)", "NEAR is not supported"),
        ("NEAR (a b)", "NEAR is not supported"),
        ("a " * (MOST_WORDS + 1), f"more than {MOST_WORDS:,} words"),
        ('"' + "a " * (MOST_WORDS + 1) + '"', f"more than {MOST_WORDS:,} words"),
        ("su*per", "* ends a prefix"),
        ("*", "* ends a prefix"),
        ("a**", "* ends a prefix"),
        ("first-sta*", "a prefix is one word"),
        ('"dark mat"*', "a prefix is one word"),
        ("a + b", "+ joins nothing here"),
        ("x" * (MOST_QUERY_CHARS + 1), f"more than {MOST_QUERY_CHARS:,} characters"),
        ("(" * (MOST_DEPTH + 1) + "a" + ")" * (MOST_DEPTH + 1), "parentheses nested more than"),
        ("a" + " NOT a" * (MOST_DEPTH + 1), "it nests more than"),
    ],
)
def test_a_query_outside_the_grammar_is_refused_with_what_to_write(query: str, problem: str) -> None:
    with pytest.raises(InvalidRequestError, match="the query is not understood") as refused:
        parsed(query)
    assert problem in refused.value.message
    assert refused.value.remedy == REMEDIES.get(problem, SYNTAX)


LONG = "a" * (MOST_ECHOED + 1)
LEAF = [
    *("python -java", "-5", "a OR -b*", "a AND -b", "python --java", "-" * 3 + "x", "a -NOT", "-OR", "-" + LONG),
    *("-" + "_" * MOST_ECHOED + "x", "report -https://example.org/" + "p" * 50, f"-{LONG}-b", f"-{LONG[2:]}*"),
]
NO_LEAF = ["-x*y", "-*a", "-a**", "-a*b*", f"-{LONG}*b"]
OPERATOR_WORDS = frozenset({"AND", "OR", "NOT"})
WORDISH = st.one_of(st.sampled_from("ab5_-*.'\N{LATIN SMALL LETTER E WITH ACUTE}"), st.characters())


def _minus_remedy(query: str) -> str:
    try:
        parsed(query)
    except InvalidRequestError as refused:
        return refused.remedy if "no word starts with -" in refused.message else ""
    return ""


def _refused_word(query: str) -> str:
    return next(each for each in re.split(r'[\s"()\x00]+', query) if each.startswith("-") and tokens(each))


def _leaf(word: str) -> Expression:
    stripped = word.lstrip("-")
    try:
        return parsed(stripped.lower() if stripped in OPERATOR_WORDS else stripped)
    except InvalidRequestError:
        return NOTHING


def _examples(remedy: str) -> list[str]:
    return re.findall(r'e\.g\. "([^"]*)"', remedy)


def _leaves_out(remedy: str, word: str) -> bool:
    examples = _examples(remedy)
    return len(examples) == 1 and parsed(examples[0]) == Not(Term("contract"), _leaf(word))


def _searches_for(remedy: str, word: str) -> bool:
    searched: list[str] = re.findall(r'write "([^"]*)" to search for it', remedy)
    return len(searched) == 1 and parsed(f'"{searched[0]}"') == parsed(f'"{word}"')


@pytest.mark.parametrize("query", LEAF)
def test_the_remedy_for_a_word_after_a_minus_names_a_query_that_leaves_it_out(query: str) -> None:
    word, remedy = _refused_word(query), _minus_remedy(query)
    assert _leaves_out(remedy, word)
    assert _searches_for(remedy, word)


@pytest.mark.parametrize("query", NO_LEAF)
def test_the_remedy_for_a_minus_before_no_word_alone_says_how_to_search_for_it(query: str) -> None:
    word, remedy = _refused_word(query), _minus_remedy(query)
    assert _leaf(word) == NOTHING
    assert _examples(remedy) == []
    assert _searches_for(remedy, word)


def test_the_remedy_for_a_word_too_long_to_write_out_holds_none_of_it() -> None:
    remedy = _minus_remedy("-" + "a" * (MOST_SPELLED_LENGTH + 1))
    assert remedy.startswith("write ")
    assert "e.g." not in remedy
    assert LONG not in remedy


@pytest.mark.parametrize("query", ["-_", "a -_ b", "-" + "_" * 3])
def test_a_minus_before_no_word_is_left_out_like_other_punctuation(query: str) -> None:
    assert parsed(query) == parsed(query.replace("_", ""))


@few(300)
@given(st.one_of(st.text(WORDISH, max_size=MOST_ECHOED), st.text(WORDISH, min_size=MOST_ECHOED - 2, max_size=200)))
def test_every_remedy_for_a_minus_names_queries_read_as_it_says(text: str) -> None:
    word = re.split(r'[\s"()\x00]', f"-{text}", maxsplit=1)[0]
    assume(tokens(word))
    remedy = _minus_remedy(f"-{text}")
    assert _searches_for(remedy, word)
    assert _leaves_out(remedy, word) if _leaf(word) != NOTHING else _examples(remedy) == []


@pytest.mark.parametrize(
    "query",
    ['halo "' + "dark matter " * 5_000, "su*" + "per" * 20_000 + "*", "first-" + "sta" * 20_000 + "*"],
    ids=["an open quote", "a star inside", "a prefix of two words"],
)
def test_a_refusal_of_a_long_query_says_where_and_stays_short(query: str) -> None:
    with pytest.raises(InvalidRequestError) as refused:
        parsed(query)
    assert len(refused.value.message) < 200


def test_a_quote_left_open_is_said_by_where_it_starts() -> None:
    with pytest.raises(InvalidRequestError) as refused:
        parsed('halo "dark matter')
    assert refused.value.message == "the query is not understood: a quote is not closed: the one at character 6"


def test_parentheses_nested_as_deep_as_allowed_are_read() -> None:
    assert parsed("(" * MOST_DEPTH + "a" + ")" * MOST_DEPTH) == a


def test_a_leaf_written_twice_is_counted_twice() -> None:
    assert leaves(parsed('a OR (a AND "b c")')) == (a, a, Phrase(("b", "c")))
    assert leaves(NOTHING) == ()


@pytest.mark.parametrize(
    "query, expression",
    [
        ("dark matter halo", Or((Term("dark"), Term("matter"), Term("halo")))),
        ('"dark matter" halo*', Or((Phrase(("dark", "matter")), Prefix("halo")))),
        (f"a {DASH} b", Or((a, b))),
        ("(a b)", Or((a, b))),
        ("a _", a),
        ("a", None),
        ("first-stage", None),
        ("a OR b", None),
        ("a NOT b", None),
        ("a AND b", None),
        (f"{DASH} {DASH}", None),
    ],
)
def test_a_query_of_words_alone_is_relaxed_to_any_of_them(query: str, expression: Expression | None) -> None:
    assert relaxed(query) == expression


ROWS = tuple(" ".join(chosen) for n in range(1, 4) for chosen in combinations("abcde", n))
COMPARED, MOST_TRIED = 300, 3000
SYNTAX = 'write words, "phrases", prefix*, AND, OR, NOT and (parentheses), e.g. (bert OR roberta) AND "fine tuning"'
PREFIX = "end one word of letters and digits with *, e.g. superconduct*"
REMEDIES = {
    LEAVES_NOTHING: (
        'write NOT before the phrase or group, after the words to search for, e.g. python NOT "java script" or '
        "python NOT (java script); or leave the - out to search for it"
    ),
    "a quote is not closed": 'close it, or write "" for a quote inside quotes',
    "NEAR is not supported": 'write the words side by side, or as a "phrase"',
    "'-java': no word starts with -": (
        'write NOT java after the words to search for, to leave out what holds it, e.g. "contract NOT java"; '
        'or write "-java" to search for it'
    ),
    "'-5': no word starts with -": (
        'write NOT 5 after the words to search for, to leave out what holds it, e.g. "contract NOT 5"; '
        'or write "-5" to search for it'
    ),
    "'-b*': no word starts with -": (
        'write NOT b* after the words to search for, to leave out what holds it, e.g. "contract NOT b*"; '
        'or write "-b*" to search for it'
    ),
    "'--java': no word starts with -": (
        'write NOT java after the words to search for, to leave out what holds it, e.g. "contract NOT java"; '
        'or write "--java" to search for it'
    ),
    "* ends a prefix": PREFIX,
    "a prefix is one word": PREFIX,
    "+ joins nothing here": 'put the words of a phrase in quotes, e.g. "dark matter"',
    f"more than {MOST_WORDS:,} words": "ask with fewer words",
    f"more than {MOST_QUERY_CHARS:,} characters": "ask in fewer words",
}


def pick[T](rng: np.random.Generator, items: Sequence[T]) -> T:
    return items[int(rng.integers(len(items)))]


def random_query(rng: np.random.Generator, depth: int = 0) -> str:
    if depth > 2 or rng.random() < 0.3:
        words = [pick(rng, "abcdefx" + DASH) for _ in range(pick(rng, [1, 1, 2]))]
        written = [f'"{word}"' if rng.random() < 0.3 else word for word in words]
        return pick(rng, [" ", " ", " + "]).join(each + ("*" if rng.random() < 0.2 else "") for each in written)
    left, right = random_query(rng, depth + 1), random_query(rng, depth + 1)
    left = f"({left})" if rng.random() < 0.3 else left
    right = f"({right})" if rng.random() < 0.3 else right
    return f"{left} {pick(rng, ['AND', 'OR', 'NOT'])} {right}"


@few(3)
@given(st.integers(0, 2**32 - 1))
def test_random_queries_match_what_fts5_matches(seed: int) -> None:
    rng = np.random.default_rng(seed)
    held = {word: mask(*(word in row.split() for row in ROWS)) for word in "abcdefx"}
    present: dict[Leaf, Mask] = {Term(word): found for word, found in held.items()}
    present |= {Prefix(word): found for word, found in held.items()}
    compared = 0
    with closing(sqlite3.connect(":memory:")) as db:
        db.execute("CREATE VIRTUAL TABLE t USING fts5(x, tokenize='unicode61 remove_diacritics 2')")
        db.executemany("INSERT INTO t(rowid, x) VALUES (?, ?)", list(enumerate(ROWS, 1)))
        for _ in range(MOST_TRIED):
            if compared == COMPARED:
                break
            query = random_query(rng)
            try:
                matched = cast(
                    "list[tuple[int]]", db.execute("SELECT rowid FROM t WHERE t MATCH ?", (query,)).fetchall()
                )
                want = {row for (row,) in matched}
            except sqlite3.OperationalError:
                continue
            try:
                expression = parsed(query)
            except InvalidRequestError:
                continue
            named = leaves(expression)
            found = {
                n + 1
                for n in range(len(ROWS))
                if expression != NOTHING and held_by(expression, {leaf for leaf in named if present[leaf][n]})[0]
            }
            assert found == want, query
            compared += 1
    assert compared == COMPARED


def mask(*values: int) -> Mask:
    return np.array(values, np.bool_)


def test_a_query_of_as_many_words_as_allowed_is_read() -> None:
    assert words_in(parsed("a " * MOST_WORDS)) == MOST_WORDS
