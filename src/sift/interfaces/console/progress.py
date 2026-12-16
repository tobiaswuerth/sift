from collections.abc import Mapping
from dataclasses import dataclass, replace
from types import MappingProxyType
from typing import NamedTuple

from sift.api.events import (
    Advanced,
    CollectionStarted,
    FilesKept,
    Finished,
    Lending,
    Listening,
    Noted,
    Phase,
    PhaseDone,
    PhaseStarted,
    Sharing,
    Told,
)
from sift.api.serving import WORKER_VARIABLE
from sift.interfaces.console.shell import command
from sift.interfaces.console.style import Style, Tone, paint
from sift.interfaces.console.text import fitted, labelled, printable
from sift.interfaces.console.units import duration, rate

PASSAGES = ("passage", "passages")
UNITS = MappingProxyType(
    {
        Phase.REMAKE: PASSAGES,
        Phase.SCAN: ("file", "files"),
        Phase.READ: ("file", "files"),
        Phase.MERGE: PASSAGES,
        Phase.EMBED: PASSAGES,
        Phase.LOAD: ("model", "models"),
        Phase.COMPILE: ("model", "models"),
        Phase.ORDER: PASSAGES,
        Phase.COPY: ("MB", "MB"),
        Phase.TITLE: ("note", "notes"),
        Phase.MEASURE: ("question", "questions"),
        Phase.CARRY: PASSAGES,
        Phase.CHECK: PASSAGES,
    }
)
RATED = frozenset(
    {
        Phase.REMAKE,
        Phase.READ,
        Phase.MERGE,
        Phase.EMBED,
        Phase.COPY,
        Phase.TITLE,
        Phase.MEASURE,
        Phase.CARRY,
        Phase.CHECK,
    }
)
QUIET_WHEN_NONE = frozenset({Phase.LOAD, Phase.COMPILE})
SHORTEST_RATED = 0.05
INDENT = "  "
LABEL = 6
COUNT = 10
UNIT = 8
SPEED = 16
TIME = 10
BAR = 16
STOP_HINT = "Ctrl+C stops it and its jobs; sift jobs lists them"
LENDING_STOP_HINT = "Ctrl+C stops it"
KEY_SHOWN_NOT = "<key>"
KEEP_THE_KEY = "the key private: it lets a machine use this worker; it is shown here alone, not in the log"
SET_ELSEWHERE = "on the machines that send it work"
SEARCHED_ELSEWHERE = "on the machines that search it"
KEEP_THE_SHARED_KEY = (
    "the key private: it lets a machine search the collections shared; it is shown here alone, not in the log"
)
FILLED = "\N{BOX DRAWINGS HEAVY HORIZONTAL}"
EMPTY = "\N{BOX DRAWINGS LIGHT HORIZONTAL}"
DOT = "\N{MIDDLE DOT}"


@dataclass(frozen=True, slots=True)
class Running:
    phase: Phase
    total: int | None
    done: int
    started: float


@dataclass(frozen=True, slots=True)
class View:
    name: str = ""
    collections: int = 0
    started: float = 0.0
    running: Running | None = None
    kept: int | None = None


@dataclass(frozen=True, slots=True)
class Looks:
    style: Style
    platform: str
    shows_secrets: bool = False


def _label(label: str, tone: Tone | None, style: Style) -> str:
    padding = " " * (LABEL - len(label))
    return INDENT + (paint(label, tone, style) if tone else label) + padding


def _counted(phase: Phase, count: int) -> str:
    one, many = UNITS[phase]
    unit = one if count == 1 else many
    return f"{count:>{COUNT},} {unit:<{UNIT}}"


def _speed(phase: Phase, count: int, seconds: float) -> str:
    rated = phase in RATED and count > 1 and seconds >= SHORTEST_RATED
    return f" {rate(count, seconds, UNITS[phase][1])}" if rated else ""


def _row(running: Running, count: int, now: float, style: Style) -> str:
    seconds = now - running.started
    speed = _speed(running.phase, count, seconds)
    took = paint(f"{duration(seconds):>{TIME}}", Tone.SECONDARY, style)
    return f"{_label(running.phase, None, style)}{_counted(running.phase, count)}{speed:>{SPEED}}{took}"


def _done(finished: Finished, view: View, now: float, looks: Looks) -> tuple[str, ...]:
    style = looks.style
    parts = [f"+{finished.added:,}  ~{finished.changed:,}  -{finished.removed:,}"]
    if finished.unreadable:
        parts.append(paint(f"{finished.unreadable:,} with problems", Tone.WARNING, style))
    parts.append(duration(now - view.started))
    line = _label("done", Tone.DONE, style) + f"  {DOT}  ".join(parts)
    if not finished.unreadable:
        return (line,)
    listing = command(("sift", "status", view.name, "--unreadable"), looks.platform)
    return line, " " * (len(INDENT) + LABEL) + paint(listing, Tone.SECONDARY, style)


class _Offer(NamedTuple):
    verb: str
    label: str
    told: str
    elsewhere: str
    keep: str
    after: tuple[tuple[str, str], ...]


OFFERS: Mapping[type[Lending | Sharing], _Offer] = MappingProxyType(
    {
        Lending: _Offer(
            "lend", "set", f"{WORKER_VARIABLE}={{address}}", SET_ELSEWHERE, KEEP_THE_KEY, (("stop", LENDING_STOP_HINT),)
        ),
        Sharing: _Offer("share", "run", "sift connect NAME {address}", SEARCHED_ELSEWHERE, KEEP_THE_SHARED_KEY, ()),
    }
)


def _offered(offered: Lending | Sharing, looks: Looks) -> tuple[str, ...]:
    offer, machine, style = OFFERS[type(offered)], printable(offered.machine), looks.style
    key = printable(offered.key) if looks.shows_secrets else KEY_SHOWN_NOT
    told = offer.told.format(address=f"https://{key}@{machine}:{offered.port}")
    return (
        labelled(offer.verb, f"https://{machine}:{offered.port}", Tone.STRONG, style),
        labelled(offer.label, told) + f"  {paint(offer.elsewhere, Tone.SECONDARY, style)}",
        labelled("keep", offer.keep, Tone.WARNING, style),
        *(labelled(label, said) for label, said in offer.after),
    )


def _said(said: Noted | Listening | Lending | Sharing, looks: Looks) -> tuple[str, ...]:
    style = looks.style
    if isinstance(said, Lending | Sharing):
        return _offered(said, looks)
    if isinstance(said, Listening):
        return (
            labelled("serve", f"{printable(said.url)}  {printable(said.home)}", Tone.STRONG, style),
            labelled("stop", STOP_HINT),
        )
    fix = (labelled("fix", said.remedy, Tone.SECONDARY, style),) if said.remedy else ()
    return (labelled("note", said.text, Tone.WARNING, style), *fix)


def _header(started: CollectionStarted, style: Style) -> str:
    name, folder = printable(started.name), printable(started.folder)
    return f"{paint(name, Tone.STRONG, style)}  {paint(folder, Tone.SECONDARY, style)}"


def _progressed(view: View, event: Advanced | FilesKept) -> View:
    if isinstance(event, FilesKept):
        return replace(view, kept=event.files)
    running = view.running
    return view if running is None else replace(view, running=replace(running, done=event.done))


def shown(view: View, event: Told, now: float, looks: Looks) -> tuple[View, tuple[str, ...]]:
    match event:
        case CollectionStarted():
            gap = ("",) if view.collections else ()
            return View(event.name, view.collections + 1, now), (*gap, _header(event, looks.style))
        case PhaseStarted():
            return replace(view, running=Running(event.phase, event.total, 0, now), kept=None), ()
        case Advanced() | FilesKept():
            return _progressed(view, event), ()
        case PhaseDone():
            running = view.running
            quiet = running is None or (running.phase in QUIET_WHEN_NONE and not event.count)
            lines = () if quiet or running is None else (_row(running, event.count, now, looks.style),)
            return replace(view, running=None, kept=None), lines
        case Noted() | Listening() | Lending() | Sharing():
            return view, _said(event, looks)
        case _:
            return replace(view, running=None), _done(event, view, now, looks)


def _bar(done: int, total: int) -> str:
    filled = round(BAR * done / total) if total else BAR
    return FILLED * filled + EMPTY * (BAR - filled)


def running_line(view: View, now: float, columns: int) -> str | None:
    running = view.running
    if running is None:
        return None
    seconds, head = now - running.started, f"{INDENT}{running.phase:<{LABEL}}"
    if running.total is None:
        found = _counted(running.phase, running.done) if running.done else " " * (COUNT + 1 + UNIT)
        return fitted(f"{head}{found}{'':>{SPEED}}{duration(seconds):>{TIME}}", columns - 1)
    total, done = running.total, running.done
    within = min(done, total)
    share = within / total if total else 1.0
    per_second = done / seconds if seconds > 0 else 0.0
    left = f"{duration((total - within) / per_second)} left" if per_second and within < total else ""
    progress = f"{_bar(within, total)} {share:>4.0%}{_speed(running.phase, done, seconds):>{SPEED}}  {left}"
    return fitted(f"{head}{_counted(running.phase, done)}{progress}".rstrip(), columns - 1)
