from sift.api.collections import Status
from sift.api.sharing import MachineConnected, MachineDisconnected
from sift.interfaces.cli.shown.outcome import Shown, fix
from sift.interfaces.console.style import Style, Tone
from sift.interfaces.console.text import labelled, table

MACHINE_HEADER = ("collection", "machine", "documents", "passages")


def machines(result: Status, style: Style) -> tuple[tuple[str, ...], tuple[str, ...]]:
    rows = [
        (f"{machine.name}:{one.name}", machine.url, f"{one.documents:,}", f"{one.passages:,}")
        for machine in result.machines
        for one in machine.collections
    ]
    shown = ("", *table((MACHINE_HEADER, *rows), frozenset({2, 3}))) if rows else ()
    told = tuple(
        line
        for machine in result.machines
        if machine.problem is not None
        for line in (
            labelled("away", f"{machine.name}: {machine.problem.message}", Tone.WARNING, style),
            *fix(machine.problem.remedy, style),
        )
    )
    return shown, told


def connected(result: MachineConnected, _platform: str, style: Style) -> Shown:
    names = ", ".join(one.name for one in result.collections) or "nothing yet"
    return Shown((), (labelled("on", f"{result.name}: {result.url}, sharing {names}", Tone.DONE, style),))


def disconnected(result: MachineDisconnected, _platform: str, style: Style) -> Shown:
    return Shown((), (labelled("off", f"{result.name}: searched no more", Tone.DONE, style),))
