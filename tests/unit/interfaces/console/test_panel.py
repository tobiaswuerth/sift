from dataclasses import replace

from sift.api.board import ClientShown, HomeBoard, PeerShown, QueryShown, QueryState, WorkerBoard, WorkShown
from sift.api.collections import Audience
from sift.api.jobs import ServedJob
from sift.interfaces.console.panel import home_lines, worker_lines
from sift.interfaces.console.style import PLAIN, Style, Tone, paint
from sift.interfaces.console.text import width

S, A, M, Q, F = QueryState.SEARCHING, QueryState.ASKING, QueryState.MODEL, QueryState.QUEUED, QueryState.FAILED
STATES = (S, Q, A, S, F, M, A, S)
BUSY = HomeBoard(
    tuple(QueryShown("search", state, Audience.AGENTS) for state in STATES),
    412,
    3,
    (
        PeerShown("laptop", "https://192.0.2.7:8767", round_trip=0.003, heard=4.0),
        PeerShown("nas", "https://192.0.2.9:8767", 1, 0.041, 12.0, "timed out"),
        PeerShown("desk", "https://192.0.2.10:8767", 3, 0.002, 125.0, "timed out"),
        PeerShown("gone", "https://192.0.2.11:8767", 2, reason="No route to host"),
        PeerShown("new", "https://192.0.2.12:8767"),
        PeerShown("older", "https://192.0.2.13:8767", round_trip=0.004, heard=1.0, pinged=False),
    ),
    PeerShown("gpu-box", "https://192.0.2.8:8766", round_trip=0.002, heard=3.0),
    (
        ServedJob(3, "index", running=True, seconds=12.0, watched=False, collection="notes"),
        ServedJob(4, "embed", running=False, seconds=2.0, watched=False),
    ),
)
WORKING = WorkerBoard(
    "an/embedder",
    resting=True,
    work=(
        WorkShown("embed", running=True, asked_by="192.0.2.7"),
        WorkShown("rerank", running=False, asked_by="192.0.2.9"),
    ),
    done=1204,
    failed=1,
    clients=(ClientShown("192.0.2.7", 3.0), ClientShown("192.0.2.9", 125.0)),
)


def test_an_idle_home_says_nothing_is_in_flight_and_what_the_last_hour_held() -> None:
    assert home_lines(HomeBoard(), 80, PLAIN) == (" queries  none in flight · 0 answered · 0 failed in the last hour",)


def test_a_busy_home_shows_a_dot_for_each_query_by_its_state_and_each_machine_by_its_pings() -> None:
    assert home_lines(BUSY, 120, PLAIN) == (
        " queries  ●●●◐◐◆○✗  412 answered · 3 failed in the last hour",
        "machines  laptop ● 3 ms",
        "          nas ◐ 1 ping missed: timed out · last answered 12 s ago",
        "          desk ✗ 3 pings missed: timed out · last answered 2 m 5 s ago",
        "          gone ✗ 2 pings missed: No route to host · never answered",
        "          new ○ not pinged yet",
        "          older ● an older sift: not pinged",
        "  worker  gpu-box ● 2 ms",
        "    jobs  #3 index notes · running for 12 s",
        "          #4 embed · waiting for 2.0 s",
    )


def test_more_queries_than_a_row_holds_are_counted_and_no_line_is_wider_than_the_terminal() -> None:
    many = replace(BUSY, queries=tuple(QueryShown("query", S if at < 37 else A, Audience.PEOPLE) for at in range(40)))
    lines = home_lines(many, 40, PLAIN)
    assert (lines[0], max(map(width, lines))) == (" queries  ●37 ◐3  412 answered · 3 fail", 39)


def test_each_dot_is_painted_with_the_tone_of_its_state() -> None:
    coloured = Style(colour=True)
    painted = home_lines(HomeBoard((QueryShown("get", F, Audience.PEOPLE),)), 80, coloured)[0]
    assert paint("✗", Tone.ERROR, coloured) in painted


def test_a_worker_shows_its_model_its_work_and_the_machines_it_heard_from() -> None:
    assert worker_lines(WORKING, 120, PLAIN) == (
        "  worker  an/embedder · resting",
        "    work  ◆ embed from 192.0.2.7 · ○ rerank from 192.0.2.9  1,204 done · 1 failed in the last hour",
        " clients  192.0.2.7 3 s ago · 192.0.2.9 2 m 5 s ago",
    )
    idle = worker_lines(WorkerBoard("an/embedder", resting=False), 120, PLAIN)
    assert idle == (
        "  worker  an/embedder · ready",
        "    work  none in flight · 0 done · 0 failed in the last hour",
        " clients  none yet",
    )


def test_dots_are_drawn_while_they_fit_and_counted_from_the_first_that_does_not() -> None:
    room = 40 - 1 - len(" queries  ")
    fitting, over = (
        replace(BUSY, queries=tuple(QueryShown("query", S, Audience.PEOPLE) for _ in range(many)))
        for many in (room, room + 1)
    )
    assert (home_lines(fitting, 40, PLAIN)[0], home_lines(over, 40, PLAIN)[0]) == (
        f" queries  {'●' * room}",
        f" queries  ●{room + 1}  412 answered · 3 failed ",
    )
