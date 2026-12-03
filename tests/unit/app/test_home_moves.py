import shutil
from pathlib import Path

import pytest

from sift.api.collections import AddCollection, MoveCollections, RemoveCollection, ShowStatus
from sift.app.collections import add, remove, status
from sift.app.moving import Moving, move
from tests.files import linked, moved_folder, write
from tests.homes import found, home_of, indexed, notes_of, quiet

NOTES = {"notes/glacier.md": "# Glacier\n\nIce moves slowly.\n"}
FJORD = "# Fjord\n\nIce carved it.\n"


@pytest.fixture
def home(tmp_path: Path) -> Path:
    return home_of(tmp_path, NOTES)


def stores(home: Path) -> list[str]:
    return [one.store for one in status(home, ShowStatus()).collections]


def folders(home: Path) -> list[str]:
    return [one.folder for one in status(home, ShowStatus()).collections]


def holding_its_folder(tmp_path: Path) -> Path:
    home = tmp_path / "home"
    write(home / "docs" / "glacier.md", NOTES["notes/glacier.md"])
    add(home, AddCollection(str(home / "docs")))
    indexed(home)
    return home


def copied(home: Path, to: Path) -> Path:
    shutil.copytree(home, to)
    return to


def test_a_copied_home_indexes_and_searches_its_own_stores(home: Path, tmp_path: Path) -> None:
    copy = copied(home, tmp_path / "copy")
    assert stores(copy) == [str(copy.resolve() / "collections" / "notes.sqlite")]
    write(tmp_path / "notes" / "fjord.md", FJORD)
    indexed(copy)
    assert found(copy, "ice") == ["notes/fjord.md", "notes/glacier.md"]
    assert found(home, "ice") == ["notes/glacier.md"]


def test_a_collection_removed_in_a_copied_home_leaves_the_original_s_store(home: Path, tmp_path: Path) -> None:
    copy = copied(home, tmp_path / "copy")
    remove(copy, RemoveCollection("notes"))
    assert not list((copy / "collections").glob("notes.sqlite*"))
    assert found(home, "ice") == ["notes/glacier.md"]
    assert stores(home) == [str(home.resolve() / "collections" / "notes.sqlite")]


def test_a_store_moved_in_a_copied_home_leaves_the_original_s_store(home: Path, tmp_path: Path) -> None:
    copy = copied(home, tmp_path / "copy")
    move(copy, MoveCollections(("notes",), to=str(tmp_path / "elsewhere")), quiet, Moving())
    assert stores(copy) == [str(tmp_path / "elsewhere" / "notes.sqlite")]
    assert not (copy / "collections" / "notes.sqlite").exists()
    assert found(home, "ice") == found(copy, "ice") == ["notes/glacier.md"]


def test_a_moved_home_names_its_stores_where_they_now_lie_and_indexes_and_searches_them(
    home: Path, tmp_path: Path
) -> None:
    there = moved_folder(home, tmp_path / "there")
    assert stores(there) == [str(there.resolve() / "collections" / "notes.sqlite")]
    assert found(there, "ice") == ["notes/glacier.md"]
    write(tmp_path / "notes" / "fjord.md", FJORD)
    indexed(there)
    assert found(there, "ice") == ["notes/fjord.md", "notes/glacier.md"]


def test_a_moved_home_moves_its_stores(home: Path, tmp_path: Path) -> None:
    there = moved_folder(home, tmp_path / "there")
    move(there, MoveCollections(("notes",), to=str(tmp_path / "elsewhere")), quiet, Moving())
    assert stores(there) == [str(tmp_path / "elsewhere" / "notes.sqlite")]
    assert found(there, "ice") == ["notes/glacier.md"]


def test_a_moved_home_removes_its_stores_and_adds_the_folder_again(home: Path, tmp_path: Path) -> None:
    there = moved_folder(home, tmp_path / "there")
    removed = remove(there, RemoveCollection("notes"))
    assert (removed.documents, removed.problem) == (1, None)
    assert not list((there / "collections").glob("notes.sqlite*"))
    add(there, AddCollection(str(tmp_path / "notes")))
    indexed(there)
    assert found(there, "ice") == ["notes/glacier.md"]


def test_a_store_placed_elsewhere_is_found_at_its_own_place_after_its_home_moved(tmp_path: Path) -> None:
    write(tmp_path / "notes" / "glacier.md", NOTES["notes/glacier.md"])
    home = tmp_path / "home"
    add(home, AddCollection(str(tmp_path / "notes"), store=str(tmp_path / "big")))
    indexed(home)
    there = moved_folder(home, tmp_path / "there")
    assert stores(there) == [str((tmp_path / "big").resolve() / "notes.sqlite")]
    assert found(there, "ice") == ["notes/glacier.md"]


def test_a_store_left_open_by_a_removal_is_deleted_by_the_next_index_after_its_home_moved(
    home: Path, tmp_path: Path
) -> None:
    store = notes_of(home).store

    def held_open(file: Path) -> None:
        if file == store:
            raise PermissionError(13, "The process cannot access the file", str(file))
        file.unlink()

    remove(home, RemoveCollection("notes"), held_open)
    there = moved_folder(home, tmp_path / "there")
    add(there, AddCollection(str(tmp_path / "notes"), name="again"))
    assert (there / "collections" / "notes.sqlite").exists()
    indexed(there)
    assert not (there / "collections" / "notes.sqlite").exists()


def test_the_folder_of_a_collection_elsewhere_stays_where_it_is_after_its_home_moved(
    home: Path, tmp_path: Path
) -> None:
    there = moved_folder(home, tmp_path / "there")
    assert folders(there) == [str((tmp_path / "notes").resolve())]


def test_a_moved_home_indexes_the_folder_of_a_collection_inside_it_where_it_now_lies(tmp_path: Path) -> None:
    there = moved_folder(holding_its_folder(tmp_path), tmp_path / "there")
    assert folders(there) == [str(there.resolve() / "docs")]
    write(there / "docs" / "fjord.md", FJORD)
    indexed(there)
    assert found(there, "ice") == ["docs/fjord.md", "docs/glacier.md"]


def test_a_copied_home_indexes_its_own_folder_of_a_collection_inside_it(tmp_path: Path) -> None:
    home = holding_its_folder(tmp_path)
    copy = copied(home, tmp_path / "copy")
    write(copy / "docs" / "fjord.md", FJORD)
    indexed(copy)
    assert found(copy, "ice") == ["docs/fjord.md", "docs/glacier.md"]
    assert found(home, "ice") == ["docs/glacier.md"]
    assert folders(home) == [str(home.resolve() / "docs")]


def test_a_home_reached_through_a_link_uses_the_stores_where_the_link_now_leads(tmp_path: Path) -> None:
    write(tmp_path / "notes" / "glacier.md", NOTES["notes/glacier.md"])
    home, link = tmp_path / "home", tmp_path / "link"
    home.mkdir()
    linked(link, str(home), folder=True)
    add(link, AddCollection(str(tmp_path / "notes")))
    indexed(link)
    copy = copied(home, tmp_path / "copy")
    link.unlink()
    linked(link, str(copy), folder=True)
    assert stores(link) == [str(copy.resolve() / "collections" / "notes.sqlite")]
    remove(link, RemoveCollection("notes"))
    assert not list((copy / "collections").glob("notes.sqlite*"))
    assert found(home, "ice") == ["notes/glacier.md"]
