from collections import Counter
from collections.abc import Sequence
from types import MappingProxyType

from sift.api.board import HomeBoard, PeerShown, QueryState, WorkerBoard, WorkShown
from sift.api.jobs import ServedJob
from sift.domain.text.wording import counted
from sift.interfaces.console.style import Style, Tone, paint
from sift.interfaces.console.text import fitted, printable, width
from sift.interfaces.console.units import SHORT, duration
from sift.remote.pulses import FEWEST_MISSED_PINGS

LABEL = 8
GAP = "  "
SEPARATOR = " · "
type Segment = tuple[str, Tone | None]
DOTS: MappingProxyType[QueryState, Segment] = MappingProxyType(
    {
        QueryState.SEARCHING: ("●", Tone.DONE),
        QueryState.ASKING: ("◐", Tone.WARNING),
        QueryState.MODEL: ("◆", Tone.BUSY),
        QueryState.QUEUED: ("○", Tone.SECONDARY),
        QueryState.FAILED: ("✗", Tone.ERROR),
    }
)
UP: Segment = ("●", Tone.DONE)
SUSPECT: Segment = ("◐", Tone.WARNING)
DOWN: Segment = ("✗", Tone.ERROR)
UNKNOWN: Segment = ("○", Tone.SECONDARY)


def _line(label: str, segments: Sequence[Segment], columns: int, style: Style) -> str:
    room, used, drawn = columns - 1, 0, list[str]()
    for text, tone in ((f"{label:>{LABEL}}{GAP}", None), *segments):
        kept = fitted(text, room - used)
        drawn.append(kept if tone is None else paint(kept, tone, style))
        used += width(kept)
    return "".join(drawn)


def _ago(seconds: float) -> str:
    return f"{seconds:.0f} s ago" if seconds < SHORT else f"{duration(seconds)} ago"


def _hour(done: int, word: str, failed: int) -> str:
    return f"{done:,} {word} · {failed:,} failed in the last hour"


def _queries(board: HomeBoard, room: int) -> list[Segment]:
    said = _hour(board.answered, "answered", board.failed)
    if not board.queries:
        return [(f"none in flight · {said}", None)]
    counts = Counter(each.state for each in board.queries)
    groups = [(DOTS[state], counts[state]) for state in DOTS if counts[state]]
    if len(board.queries) <= room:
        return [*((mark * many, tone) for (mark, tone), many in groups), (f"{GAP}{said}", None)]
    marks = [segment for (mark, tone), many in groups for segment in ((" ", None), (f"{mark}{many}", tone))]
    return [*marks[1:], (f"{GAP}{said}", None)]


def _missed(peer: PeerShown) -> str:
    return f"{counted(peer.missed, 'ping')} missed: {printable(peer.reason)}"


def _pinged(peer: PeerShown) -> tuple[Segment, str]:
    if not peer.pinged:
        return UP, "an older sift: not pinged"
    if peer.missed:
        heard = "never answered" if peer.heard is None else f"last answered {_ago(peer.heard)}"
        return DOWN if peer.missed >= FEWEST_MISSED_PINGS else SUSPECT, f"{_missed(peer)} · {heard}"
    if peer.round_trip is None:
        return UNKNOWN, "not pinged yet"
    return UP, duration(peer.round_trip)


def _peer(peer: PeerShown) -> list[Segment]:
    mark, said = _pinged(peer)
    return [(f"{printable(peer.name)} ", None), mark, (f" {said}", None)]


def _job(job: ServedJob) -> list[Segment]:
    named = job.command if job.collection is None else f"{job.command} {printable(job.collection)}"
    return [(f"#{job.id} {named} · {'running' if job.running else 'waiting'} for {duration(job.seconds)}", None)]


def home_lines(board: HomeBoard, columns: int, style: Style) -> tuple[str, ...]:
    rows: list[tuple[str, list[Segment]]] = [("queries", _queries(board, columns - 1 - LABEL - len(GAP)))]
    rows += [("" if at else "machines", _peer(each)) for at, each in enumerate(board.machines)]
    rows += [] if board.worker is None else [("worker", _peer(board.worker))]
    rows += [("" if at else "jobs", _job(each)) for at, each in enumerate(board.jobs)]
    return tuple(_line(label, segments, columns, style) for label, segments in rows)


def _work(work: Sequence[WorkShown]) -> list[Segment]:
    shown = [
        segment
        for each in work
        for segment in (
            (SEPARATOR, None),
            (DOTS[QueryState.MODEL] if each.running else DOTS[QueryState.QUEUED]),
            (f" {printable(each.kind)} from {printable(each.asked_by)}", None),
        )
    ]
    return shown[1:]


def worker_lines(board: WorkerBoard, columns: int, style: Style) -> tuple[str, ...]:
    said = _hour(board.done, "done", board.failed)
    work: list[Segment] = (
        [*_work(board.work), (f"{GAP}{said}", None)] if board.work else [(f"none in flight · {said}", None)]
    )
    clients = SEPARATOR.join(f"{printable(each.address)} {_ago(each.heard)}" for each in board.clients)
    rows: list[tuple[str, list[Segment]]] = [
        ("worker", [(f"{printable(board.model)} · {'resting' if board.resting else 'ready'}", None)]),
        ("work", work),
        ("clients", [(clients or "none yet", None)]),
    ]
    return tuple(_line(label, segments, columns, style) for label, segments in rows)
