import os
import sys
from collections.abc import Callable, Mapping
from dataclasses import replace
from pathlib import Path
from types import MappingProxyType

import pytest

from sift.api.collections import AddCollection, Audience
from sift.api.embedding import EmbedCollections
from sift.api.errors import InvalidRequestError, NotFoundError, Problem
from sift.api.indexing import IndexResult
from sift.api.links import FindMentions, FindSimilar, ShowLinks
from sift.app.collections import add
from sift.app.documents import documents, located, source_of
from sift.app.embedding import embed
from sift.app.filing import Readers
from sift.app.indexing import NO_COLLECTION_REMEDY, files_of, index_files
from sift.app.links import links
from sift.app.mentions import mentions
from sift.app.searching import Watching
from sift.app.similar import similar
from sift.domain.plan.indexing import Found, Stat
from sift.ingest.scan import Reach, Scanned
from sift.storage.catalog import Collection, known_collections
from tests.files import jsonl, write
from tests.homes import asked, collection, found_ids, indexed, quiet, text_of
from tests.later import LATER, Looked
from tests.models import Hashed

AUDIENCES = (Audience.PEOPLE, Audience.AGENTS)
LEADS_OUT = "it leads outside its collection's folder"
ORDINARY = ("sub dir/Ünïcode note.md", "..notes.md", "...notes.md", "a.b.c.md", "deep/er/x.md")
POSIX_ORDINARY = ("a:b.md", "C:/x.md", "..\\x.md")
WINDOWS_OUT = (
    "C:/x/a.md",
    "C:x/a.md",
    "c:a.md",
    "//?/C:/x/a.md",
    "\\\\?\\C:\\x\\a.md",
    "//./pipe/a.md",
    "//localhost/D$/a.md",
    "\\\\localhost\\D$\\a.md",
    "/x/a.md",
    "\\x\\a.md",
    "..\\kept\\a.md",
    "sub\\..\\..\\kept\\a.md",
    "sub/..\\..\\a.md",
    "../a.md",
    "./a.md",
    "sub/./a.md",
    "..",
    "../x.jsonl#k",
)
POSIX_OUT = ("/x/a.md", "//x/a.md", "../a.md", "sub/../../a.md", "./a.md", "sub/./a.md", "..", "../x.jsonl#k")
WINDOWS_IN = ("a.md", "sub dir/Ünïcode note.md", "..notes.md", "...", ".../x.md", "a..b/c..md", "p.jsonl#a/../b")
POSIX_IN = (*WINDOWS_IN, "a:b.md", "C:/x.md", "C:x.md", "..\\x.md", "\\\\host\\x.md", "\\x.md", "p.jsonl#/x")


@pytest.fixture
def home(tmp_path: Path) -> Path:
    home = tmp_path / "home"
    records = jsonl([{"id": "r1", "text": "a record"}, {"id": "a/../b", "text": "a record keyed with steps"}])
    collection(tmp_path, home, "open", {"note.md": "Note: a public note.\n", "p.jsonl": records})
    write(tmp_path / "kept" / "private.md", "Note: keptword, never for agents.\n")
    add(home, AddCollection(str(tmp_path / "kept"), agents=False))
    write(tmp_path / "elsewhere" / "diary.md", "Note: outsideword, in no collection.\n")
    indexed(home)
    return home


def targets(tmp_path: Path) -> tuple[Path, ...]:
    kept, elsewhere = tmp_path / "kept", tmp_path / "elsewhere"
    return (kept / "private.md", kept / "third.md", elsewhere / "diary.md", elsewhere / "none.md")


def rooted(target: Path, _up: str) -> tuple[str, ...]:
    return (f"/{target.as_posix()}",)


def windows_own(target: Path, up: str) -> tuple[str, ...]:
    drive_relative = f"{target.drive}{target.relative_to(target.anchor).as_posix()}"
    return (str(target), up, f"sub\\{up}", f"//?/{target.as_posix()}", drive_relative)


OWN_FORMS: Mapping[str, Callable[[Path, str], tuple[str, ...]]] = MappingProxyType({"win32": windows_own})


def forms(tmp_path: Path, target: Path) -> tuple[str, ...]:
    up = os.path.relpath(target, tmp_path / "open")
    common = (target.as_posix(), Path(up).as_posix(), f"sub/{Path(up).as_posix()}")
    return (*common, *OWN_FORMS.get(sys.platform, rooted)(target, up))


def opened(home: Path) -> Collection:
    (found,) = (one for one in known_collections(home) if one.name == "open")
    return found


def reindexed_as(home: Path, audience: Audience, given: str, readers: Readers = LATER) -> IndexResult:
    return index_files(home, files_of(home, (given,), audience), quiet, readers=readers)


def answer_to(home: Path, given: str) -> tuple[object, ...]:
    try:
        result = reindexed_as(home, Audience.AGENTS, given)
    except InvalidRequestError as error:
        return (error.message.replace(given, "ID"), error.remedy, error.field)
    return tuple((each.id, each.state, each.note) for one in result.collections for each in one.named)


@pytest.mark.parametrize("audience", AUDIENCES)
def test_reindex_of_an_id_leading_out_of_its_collection_reads_nothing_and_asks_nothing_of_the_files(
    home: Path, tmp_path: Path, audience: Audience
) -> None:
    for target in targets(tmp_path):
        for relative in forms(tmp_path, target):
            given, looked = f"open/{relative}", Looked()
            with pytest.raises(InvalidRequestError) as caught:
                reindexed_as(home, audience, given, replace(LATER, present=looked))
            assert (caught.value.message, caught.value.remedy, looked.asked) == (
                f"{given} is in no collection",
                NO_COLLECTION_REMEDY,
                [],
            )
    assert (found_ids(home, "outsideword"), found_ids(home, "keptword")) == ([], ["kept/private.md"])


def test_reindex_answers_an_id_leading_out_the_same_whether_or_not_a_file_lies_there(
    home: Path, tmp_path: Path
) -> None:
    for at in range(len(forms(tmp_path, tmp_path))):
        assert len({answer_to(home, f"open/{forms(tmp_path, target)[at]}") for target in targets(tmp_path)}) == 1
    keyed = {answer_to(home, f"open/p.jsonl#a/{os.path.relpath(target, tmp_path)}") for target in targets(tmp_path)}
    assert keyed == {(("open/p.jsonl", "unchanged", None),)}


def test_a_record_key_with_steps_leading_out_has_the_files_asked_of_its_file_alone(home: Path, tmp_path: Path) -> None:
    looked = Looked()
    reindexed_as(home, Audience.AGENTS, "open/p.jsonl#a/../../kept/private.md", replace(LATER, present=looked))
    assert set(looked.asked) == {tmp_path / "open" / "p.jsonl"}


def test_files_given_to_index_by_a_path_leading_out_are_left_out_unasked_whether_or_not_they_exist(
    home: Path, tmp_path: Path
) -> None:
    paths = tuple(dict.fromkeys(form for target in targets(tmp_path) for form in forms(tmp_path, target)))
    looked = Looked()
    (indexed_,) = index_files(home, {opened(home): paths}, quiet, readers=replace(LATER, present=looked)).collections
    assert [(each.state, each.note) for each in indexed_.named] == [("left out", LEADS_OUT)] * len(paths)
    assert (looked.asked, found_ids(home, "outsideword")) == ([], [])


def claimed(root: Path, relative: str, _reach: Reach) -> Scanned:
    found = (root / relative).stat()
    return Scanned(Found({relative: Stat(found.st_mtime_ns, found.st_size)}))


@pytest.fixture
def stored_outside(home: Path, tmp_path: Path) -> tuple[str, ...]:
    folder, diary = tmp_path / "open", tmp_path / "elsewhere" / "diary.md"
    paths = tuple(dict.fromkeys(form for form in forms(tmp_path, diary) if (folder / form).exists()))
    index_files(home, {opened(home): paths}, quiet, readers=replace(LATER, scan_one=claimed))
    embed(home, EmbedCollections(), quiet, Hashed())
    ids = tuple(f"open/{path}" for path in paths)
    assert sorted(found_ids(home, "outsideword")) == sorted(ids)
    return ids


@pytest.mark.parametrize("audience", AUDIENCES)
def test_an_id_leading_out_is_unknown_to_get_and_to_opening_its_file_even_where_an_older_store_holds_it(
    home: Path, stored_outside: tuple[str, ...], audience: Audience
) -> None:
    got = documents(home, asked(*stored_outside), audience=audience)
    assert (got.found, [notice.code for notice in got.not_read]) == (
        (),
        [Problem.UNKNOWN_DOCUMENT] * len(stored_outside),
    )
    for id_ in stored_outside:
        with pytest.raises(NotFoundError) as caught:
            source_of(home, id_, audience=audience)
        assert caught.value.code is Problem.UNKNOWN_DOCUMENT


ASKED_OF: dict[str, Callable[[Path, str, Audience], object]] = {
    "links": lambda home, id_, audience: links(home, ShowLinks(id_), audience=audience),
    "similar": lambda home, id_, audience: similar(home, FindSimilar(id_), watching=Watching(audience=audience)),
    "mentions": lambda home, id_, audience: mentions(home, FindMentions(id_), Watching(audience=audience)),
}


@pytest.mark.parametrize("name", sorted(ASKED_OF))
@pytest.mark.parametrize("audience", AUDIENCES)
def test_an_id_leading_out_is_an_unknown_note_to_links_similar_and_mentions(
    home: Path, stored_outside: tuple[str, ...], audience: Audience, name: str
) -> None:
    for id_ in stored_outside:
        with pytest.raises(NotFoundError) as caught:
            ASKED_OF[name](home, id_, audience)
        assert caught.value.code is Problem.UNKNOWN_NOTE


@pytest.mark.parametrize(
    "platform, relative", [*(("win32", each) for each in WINDOWS_OUT), *(("linux", each) for each in POSIX_OUT)]
)
def test_an_id_leading_out_by_the_rules_of_its_platform_s_paths_names_no_place(
    home: Path, platform: str, relative: str
) -> None:
    assert located(known_collections(home), f"open/{relative}", platform=platform) is None


@pytest.mark.parametrize(
    "platform, relative", [*(("win32", each) for each in WINDOWS_IN), *(("linux", each) for each in POSIX_IN)]
)
def test_an_ordinary_id_names_its_place_by_the_rules_of_its_platform_s_paths(
    home: Path, platform: str, relative: str
) -> None:
    assert located(known_collections(home), f"open/{relative}", platform=platform) == (opened(home), relative)


@pytest.mark.parametrize("relative", ORDINARY + (POSIX_ORDINARY if sys.platform != "win32" else ()))
def test_an_ordinary_id_is_reindexed_and_read(home: Path, tmp_path: Path, relative: str) -> None:
    write(tmp_path / "open" / relative, "Note: plain words.\n")
    (indexed_,) = reindexed_as(home, Audience.AGENTS, f"open/{relative}").collections
    assert [(each.id, each.state) for each in indexed_.named] == [(f"open/{relative}", "added")]
    assert "plain words" in text_of(home, f"open/{relative}")


@pytest.mark.parametrize("key", ["r1", "a/../b"])
def test_a_record_id_is_reindexed_by_its_file_and_read(home: Path, key: str) -> None:
    (indexed_,) = reindexed_as(home, Audience.AGENTS, f"open/p.jsonl#{key}").collections
    assert [(each.id, each.state) for each in indexed_.named] == [("open/p.jsonl", "unchanged")]
    assert "a record" in text_of(home, f"open/p.jsonl#{key}")
