from dataclasses import dataclass, field
from typing import cast

from sift.api.collections import MachineStatus, SharedCollection, Status
from sift.api.errors import Problem
from sift.api.jobs import ServedJob
from sift.api.links import Unresolved
from sift.api.notices import Notice
from sift.api.wire import Json
from sift.interfaces.mcp.instructions import LISTED, instructions
from sift.interfaces.mcp.tools import Started
from tests.agent_tools import Object, tool

LAPTOP = MachineStatus(
    "laptop", "https://laptop:8767", (SharedCollection("notes", 3, 4, 2, "m", ("tags", "created"), 5, 1),)
)
TABLET = MachineStatus("tablet", "https://tablet:8767", (), Notice(Problem.MACHINE_UNAVAILABLE, "it sleeps", "wake it"))
CONNECTED = Status("/home", (), (LAPTOP, TABLET))


@dataclass(frozen=True, slots=True)
class Connected:
    sent: list[tuple[str, Json]] = field(default_factory=list[tuple[str, Json]])

    def read(self, name: str, data: Json) -> object:
        self.sent.append((name, data))
        return CONNECTED if name == "status" else Unresolved(())

    def job(self, name: str, data: Json) -> Started:
        raise AssertionError((name, data))

    def jobs(self) -> tuple[ServedJob, ...]:
        return ()


def test_collections_lists_what_connected_machines_share_and_which_machine_does_not_answer() -> None:
    answer = cast("Object", tool("collections").call(Connected(), {}))
    assert answer["collections"] == [
        {
            "name": "laptop:notes",
            "machine": "laptop",
            "url": "https://laptop:8767",
            "documents": 3,
            "passages": 4,
            "embedded": 2,
            "fields": ["tags", "created"],
            "links": 5,
            "unresolved": 1,
        },
        {"machine": "tablet", "url": "https://tablet:8767", "problem": "it sleeps; fix: wake it"},
    ]


def test_link_targets_are_listed_for_the_collections_named_here_alone() -> None:
    asked = Connected()
    _ = tool("collections").call(asked, {"names": ["laptop:notes"], "unresolved": True})
    assert asked.sent == [("status", {"names": ["laptop:notes"]})]
    both = Connected()
    _ = tool("collections").call(both, {"names": ["open", "laptop:notes"], "unresolved": True})
    assert both.sent[1] == ("unresolved", {"collections": ["open"]})


def test_the_instructions_name_what_connected_machines_share_and_who_does_not_answer() -> None:
    said = instructions(CONNECTED)
    lines = (
        LISTED,
        "- laptop:notes (on laptop): 3 documents; front matter: tags, created; 5 links, 1 unresolved",
        "- tablet (https://tablet:8767), a connected machine: it sleeps",
    )
    assert said.endswith("\n".join(lines))
    assert "laptop:notes" in instructions(Status("/home", (), (LAPTOP,)))


def test_what_machines_share_past_what_clients_keep_is_listed_without_its_fields() -> None:
    many = tuple(SharedCollection(f"collection-number-{n:03}", 1, 1, fields=("tags",)) for n in range(80))
    said = instructions(Status("/home", (), (MachineStatus("laptop", "https://laptop:8767", many),)))
    assert "laptop:collection-number-000" in said
    assert "; front matter:" not in said
