import pytest

from sift.api.fields import Fields, FieldValue
from sift.domain.text.front_matter import Kind, entries, front_matter, front_matter_links
from tests.front_matter import field, fields


@pytest.mark.parametrize(
    "line, key",
    [
        ('"title": Foo', "title"),
        ("'aliases': Foo", "aliases"),
        ('"a:b": Foo', "a:b"),
        ('"tab\\tbed": Foo', "tab\tbed"),
        ("'it''s': Foo", "it's"),
        ('"title" : Foo', "title"),
        ('"unclosed: Foo', '"unclosed'),
        ("'twas: Foo", "'twas"),
        ('"a" b: Foo', '"a" b'),
    ],
)
def test_a_quoted_key_is_read_without_its_quotes(line: str, key: str) -> None:
    assert fields(f"---\n{line}\n---\n") == {key: "Foo"}


def test_a_quoted_key_that_is_empty_or_blank_is_no_key() -> None:
    assert fields('---\ntitle: T\n"": x\n" ": y\n---\n') == {"title": "T"}


def test_a_quoted_key_the_json_reader_cannot_unescape_keeps_its_backslashes() -> None:
    assert fields('---\n"bad \\q key": Foo\n---\n') == {"bad \\q key": "Foo"}


def test_a_quoted_key_is_the_field_filters_and_links_find() -> None:
    head = front_matter("---\n'aliases': [A, B]\n\"related\": [[Anna]]\n---\n")
    assert head is not None
    assert head.fields == {"aliases": ["A", "B"], "related": "[[Anna]]"}


@pytest.mark.parametrize(
    "written, parsed",
    [
        ("[{a: 1, b: 2}]", ["{a: 1, b: 2}"]),
        ('[{"a": 1, "b": 2}, c]', [{"a": 1, "b": 2}, "c"]),
        ("[{a: 1, b: [2, 3]}, d, {e: 5, f: 6}]", ["{a: 1, b: [2, 3]}", "d", "{e: 5, f: 6}"]),
        ("[x, {a: 'b, c', d: 1}]", ["x", "{a: 'b, c', d: 1}"]),
        ("[{a: 1}, b}]", "[{a: 1}, b}]"),
    ],
)
def test_a_flow_list_splits_only_at_its_own_commas(written: str, parsed: FieldValue) -> None:
    assert field(written) == parsed


@pytest.mark.parametrize(
    "block, parsed",
    [
        ("description: first line\n  second line\n", {"description": "first line second line"}),
        ("description: first\n  second\n\t third\nyear: 2024\n", {"description": "first second third", "year": 2024}),
        ("description: first\n\n  second\n\n\n  third\n", {"description": "first\nsecond\n\nthird"}),
        ("description: first\n  second\n\n", {"description": "first second"}),
        ('description: "first\n  second"\nyear: 1\n', {"description": "first second", "year": 1}),
        ("description: 'it''s\n  here'\nyear: 1\n", {"description": "it's here", "year": 1}),
        (
            'description: "first\n\n  second\\\\ \\"x\\" y"\nyear: 1\n',
            {"description": 'first\nsecond\\ "x" y', "year": 1},
        ),
        ("description: 'a\n  b'' c'\nyear: 1\n", {"description": "a b' c", "year": 1}),
        ("description: first\n  # not a comment\nyear: 1\n", {"description": "first", "year": 1}),
        ("a: 1\n  nested: no\nb: 2\n", {"a": "1 nested: no", "b": 2}),
        ("a: 'x'\n  nested: no\nb: 2\n", {"a": "x", "b": 2}),
        ("a: [x]\n  more\nb: 2\n", {"a": ["x"], "b": 2}),
        ('a: "x\nb: 2\n', {"a": "x", "b": 2}),
        ('a: "x\n  y: 1\n', {"a": "x y: 1"}),
        ("a: '[[Anna]]\n  Meier'\n", {"a": "[[Anna]] Meier"}),
        ('a: "x \\" y\n  z \\" w\n  v"\nb: 2\n', {"a": 'x " y z " w v', "b": 2}),
        ('a: "x\n  y"\n  stray: 1\nb: 2\n', {"a": "x y", "b": 2}),
        ("tags: [\n  a\n]\n  stray\nyear: 1\n", {"tags": ["a"], "year": 1}),
        ("title : Foo\n", {"title": "Foo"}),
        ("description:\n  quokkaflume is the word\n", {"description": "quokkaflume is the word"}),
        ("description:\n  first\n  second\nyear: 1\n", {"description": "first second", "year": 1}),
        ("description:\n\n  # aside\n  first\n\n  second\n", {"description": "first\nsecond"}),
        ('description:\n  "first\n  second"\nyear: 1\n', {"description": "first second", "year": 1}),
        ("tags:\n  [a, b]\nyear: 1\n", {"tags": ["a", "b"], "year": 1}),
    ],
)
def test_a_value_continued_on_indented_lines_is_read_whole_as_yaml_folds_it(block: str, parsed: Fields) -> None:
    assert fields(f"---\n{block}---\nbody\n") == parsed


@pytest.mark.parametrize(
    "block",
    [
        '"": x\n',
        'tags:\n"": x\n',
        '" ": x\n',
        'rel: "x"\n  wombatfrob\n',
        "rel: [[Anna]]\n  wombatfrob\n",
        "# aside\n  wombatfrob\n",
        "a: 'x'\n  nested: no\n",
        "tags:\n  - a\n  wombatfrob\n",
        "tags:\n  see: x\n",
        "tags:\n-\n- a\n",
        "a: 1\n# aside\n  wombatfrob\n",
        "a: [x]\n  more\n",
    ],
)
def test_a_line_no_entry_takes_is_lost_so_the_front_matter_is_kept_as_text(block: str) -> None:
    head = front_matter(f"---\n{block}---\nbody\n")
    assert head is not None
    assert head.lost is True


@pytest.mark.parametrize(
    "block",
    [
        "a: 1\n",
        "# aside\na: 1\n\n  # aside\nb: 2\n",
        "a: first\n  second\n\nb: 2\n",
        "tags:\n  - a\n  # aside\n  - b\n\n",
        "tags: [\n  a\n]\n",
        "a: |\n  x\n\n  y\nb: >\n  z\n",
        "a:\n  first\n  second\n",
        'a: "x\n  y"\n',
        "",
    ],
)
def test_front_matter_every_line_of_which_is_taken_loses_nothing(block: str) -> None:
    head = front_matter(f"---\n{block}---\nbody\n")
    assert head is not None
    assert head.lost is False


def test_a_link_on_a_line_no_entry_takes_belongs_to_no_field() -> None:
    head = front_matter('---\ntitle: T\nrel: "x"\n  see [[Anna]]\nother: [[Bob]]\n---\n')
    assert head is not None
    assert [(link.field, link.line, link.target) for link in front_matter_links(head)] == [
        (None, 4, "Anna"),
        ("other", 5, "Bob"),
    ]


def test_a_link_in_a_value_that_begins_below_its_key_belongs_to_that_key() -> None:
    head = front_matter('---\nrelated:\n  see [[Anna]]\ntags:\n"": [[Bob]]\n---\n')
    assert head is not None
    assert [(link.field, link.line, link.target) for link in front_matter_links(head)] == [
        ("related", 3, "Anna"),
        (None, 5, "Bob"),
    ]


@pytest.mark.parametrize(
    "below, value",
    [
        ("https://example.com/page", "https://example.com/page"),
        ("10:30 in the morning", "10:30 in the morning"),
        ('"quoted: value here"', "quoted: value here"),
        ("a:b", "a:b"),
        ("[[Target:Sub]]", "[[Target:Sub]]"),
        ("'single: quoted'", "single: quoted"),
        ("[a: b]", ["a: b"]),
        ("{a: b}", "{a: b}"),
        ('"unclosed: 1', "unclosed: 1"),
        (": 5", ": 5"),
    ],
)
def test_a_value_below_its_key_holding_a_colon_that_is_no_key_is_the_value(below: str, value: FieldValue) -> None:
    head = front_matter(f"---\nkey:\n  {below}\nyear: 1\n---\nbody\n")
    assert head is not None
    assert head.fields == {"key": value, "year": 1}
    assert head.lost is False


@pytest.mark.parametrize(
    "below",
    ["a: 1", '"b c": 2', "d:", "d:\t5", "'e f': 3", "a:b: 4", "[x]: y"],
)
def test_a_value_below_its_key_that_is_a_nested_key_is_no_value(below: str) -> None:
    head = front_matter(f"---\nmeta:\n  {below}\nyear: 1\n---\nbody\n")
    assert head is not None
    assert head.fields["year"] == 1
    assert head.fields["meta"] is None
    assert head.lost is True


def test_a_key_at_the_margin_is_a_key_wherever_its_colon_stands() -> None:
    assert fields("---\nurl:http://x\ntime:10:30\n---\n") == {"url": "http://x", "time": "10:30"}


def test_a_link_in_a_nested_key_line_belongs_to_the_key_above() -> None:
    head = front_matter("---\nrelated:\n  see: [[Other]]\n---\n")
    assert head is not None
    assert [(link.field, link.line, link.target) for link in front_matter_links(head)] == [("related", 3, "Other")]


def test_a_link_in_a_value_with_a_colon_below_its_key_belongs_to_that_key() -> None:
    head = front_matter("---\nrelated:\n  [[Target:Sub]]\n---\n")
    assert head is not None
    assert [(link.field, link.line, link.target) for link in front_matter_links(head)] == [("related", 3, "Target:Sub")]


def test_a_link_on_a_line_no_item_of_a_list_takes_belongs_to_no_field() -> None:
    head = front_matter("---\ntags:\n  - alpha\n  loose [[Faraway]]\n  - [[Near]]\n---\n")
    assert head is not None
    assert [(link.field, link.line, link.target) for link in front_matter_links(head)] == [
        (None, 4, "Faraway"),
        ("tags", 5, "Near"),
    ]


def test_a_link_in_a_continued_value_is_found_with_the_line_it_is_on() -> None:
    head = front_matter("---\ntitle: T\nrelated: first\n  see [[Anna]]\n---\n")
    assert head is not None
    assert [(link.field, link.line, link.target) for link in front_matter_links(head)] == [("related", 4, "Anna")]


def test_a_quote_is_closed_by_its_own_kind_and_a_doubled_single_quote_does_not_close() -> None:
    lines = ['a: "x""', "b: 'x''", "c: 'x'''"]
    assert [entry.kind for entry, _ in entries(lines).found.values()] == [Kind.PLAIN, Kind.QUOTED, Kind.PLAIN]
