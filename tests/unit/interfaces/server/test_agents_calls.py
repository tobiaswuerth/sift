import json
import threading
from pathlib import Path
from typing import TYPE_CHECKING, cast

import pytest

from sift.api.collections import AddCollection
from sift.api.errors import JobStoppedError
from sift.api.requests import HALF_PAIR_REMEDY
from sift.app.collections import add
from sift.domain.text.json_values import MOST_DEPTH, depth
from sift.interfaces.acts.acting import Acting
from sift.interfaces.server.agents import AgentsRunning
from sift.interfaces.server.handled import HANDLED, Handled
from sift.interfaces.server.jobs import STOPPED
from sift.settings import Settings
from tests.files import write
from tests.homes import indexed
from tests.serving import running
from tests.unit.interfaces.server.test_agents import Message, posted, result
from tests.waits import joined, until

if TYPE_CHECKING:
    from sift.api.fields import FieldValue


@pytest.fixture
def home(settings: Settings, notes: Path) -> Settings:
    add(settings.home, AddCollection(str(notes)))
    indexed(settings.home)
    return settings


def test_a_tool_call_naming_an_argument_with_half_a_surrogate_pair_is_refused_and_the_answer_is_whole(
    home: Settings,
) -> None:
    arguments = {"query": "x", "\udc00": 1}
    body = json.dumps(
        {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "search", "arguments": arguments}}
    )
    with running(home) as server:
        status, _, read = posted(server, body.encode())
    called = cast("Message", cast("Message", json.loads(read))["result"])
    assert (status, called["isError"], called["content"]) == (
        200,
        True,
        [{"type": "text", "text": f"the call of search holds half a surrogate pair; fix: {HALF_PAIR_REMEDY}"}],
    )


def test_an_agent_is_given_a_field_nested_as_deep_as_the_store_keeps_it(home: Settings, notes: Path) -> None:
    nesting = "[" * MOST_DEPTH + "]" * MOST_DEPTH
    write(notes / "deep.md", f"---\ndeep: {nesting}\n---\n# Deep\n\nA zebra of a note.\n")
    indexed(home.home)
    with running(home) as server:
        called = result(
            server,
            "tools/call",
            {"name": "search", "arguments": {"query": "zebra", "mode": "keyword", "fields": ["deep"]}},
        )
    hits = cast("list[Message]", cast("Message", called["structuredContent"])["hits"])
    fields = cast("Message", hits[0]["fields"])
    assert (called.get("isError"), hits[0]["id"], depth(cast("FieldValue", fields["deep"]))) == (
        False,
        "notes/deep.md",
        MOST_DEPTH,
    )


def test_a_job_an_agent_waits_for_that_is_stopped_before_it_begins_tells_the_agent_it_was_stopped(
    home: Settings,
) -> None:
    release, began, ran, told = threading.Event(), threading.Event(), list[str](), list[str]()

    def blocked(_acting: Acting, _data: object) -> object:
        ran.append("ran")
        began.set()
        assert release.wait(30)
        return None

    def waiting(agents: AgentsRunning) -> None:
        try:
            agents.job("reindex", {"files": ["notes/halo.md"]})
        except JobStoppedError as stopped:
            told.append(stopped.message)

    handled = {**HANDLED, "reindex": Handled(blocked, writes=True)}
    with running(home) as server:
        _ = AgentsRunning(server.serving, handled, wait=0.0).job("reindex", {"files": ["notes/halo.md"]})
        assert began.wait(30)
        asking = threading.Thread(
            target=waiting, args=(AgentsRunning(server.serving, handled, wait=30.0),), daemon=True
        )
        asking.start()
        assert until(lambda: len(server.serving.jobs.listed()) == 2)
        _ = server.serving.jobs.stopped(2)
        joined(asking, 10)
        remaining = [job.id for job in server.serving.jobs.listed()]
        release.set()
    assert (told, ran, remaining) == ([STOPPED], ["ran"], [1])
