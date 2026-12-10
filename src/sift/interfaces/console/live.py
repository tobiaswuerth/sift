import threading
from collections.abc import Callable, Generator, Sequence
from contextlib import contextmanager
from dataclasses import dataclass, field

from sift.api.board import HomeBoard, WorkerBoard
from sift.api.events import Advanced, Event
from sift.interfaces.console.panel import home_lines, worker_lines
from sift.interfaces.console.progress import Looks, View, running_line, shown
from sift.interfaces.console.streams import Sink, draw, say
from sift.interfaces.console.text import width

REDRAW_SECONDS = 0.1
HEARTBEAT_SECONDS = 60.0
TICK_SECONDS = 0.5
STOP_SECONDS = 5.0
CLEARED = "\x1b[J"


@dataclass(slots=True)
class Live:
    stream: Sink | None
    looks: Looks
    redraw: bool
    columns: Callable[[], int]
    clock: Callable[[], float]
    escapes: bool = False
    view: View = field(default_factory=View)
    panels: dict[type, tuple[str, ...]] = field(default_factory=dict[type, tuple[str, ...]])
    lines: int = 0
    drawn: int = 0
    last_drawn: float = float("-inf")
    last_said: float = float("-inf")
    lock: threading.Lock = field(default_factory=threading.Lock)

    def __call__(self, event: Event) -> None:
        if isinstance(event, HomeBoard | WorkerBoard):
            self._boarded(event)
            return
        with self.lock:
            now = self.clock()
            self.view, lines = shown(self.view, event, now, self.looks)
            if lines:
                self._said(lines, now)
            if self.redraw and (not isinstance(event, Advanced) or now - self.last_drawn >= REDRAW_SECONDS):
                self._drawn(now)

    def tick(self) -> None:
        with self.lock:
            running = self.view.running
            if running is None:
                return
            now = self.clock()
            if self.redraw:
                self._drawn(now)
                return
            line = running_line(self.view, now, self.columns())
            if line is not None and now - max(self.last_said, running.started) >= HEARTBEAT_SECONDS:
                self._said((line.rstrip(),), now)

    def close(self) -> None:
        with self.lock:
            self._erased()

    def _said(self, lines: Sequence[str], now: float) -> None:
        self._erased()
        say(self.stream, lines)
        self.last_said = now

    def _boarded(self, board: HomeBoard | WorkerBoard) -> None:
        if not (self.redraw and self.escapes):
            return
        columns, style = self.columns(), self.looks.style
        lines = (
            home_lines(board, columns, style) if isinstance(board, HomeBoard) else worker_lines(board, columns, style)
        )
        with self.lock:
            self.panels[type(board)] = lines
            self._drawn(self.clock())

    def _drawn(self, now: float) -> None:
        line = running_line(self.view, now, self.columns())
        if self.panels:
            block = (*(each for lines in self.panels.values() for each in lines), *(() if line is None else (line,)))
            draw(self.stream, self._up() + "\n".join(block))
            self.lines, self.drawn, self.last_drawn = len(block), width(block[-1]), now
            return
        if line is None:
            self._erased()
            return
        draw(self.stream, "\r" + line + " " * max(self.drawn - width(line), 0))
        self.drawn, self.last_drawn = width(line), now

    def _up(self) -> str:
        return "\r" + (f"\x1b[{self.lines - 1}A" if self.lines > 1 else "") + CLEARED

    def _erased(self) -> None:
        if self.panels and self.lines:
            draw(self.stream, self._up())
            self.lines = self.drawn = 0
            return
        if self.drawn:
            draw(self.stream, "\r" + " " * self.drawn + "\r")
            self.drawn = 0


@contextmanager
def ticking(tick: Callable[[], None], interval: float = TICK_SECONDS) -> Generator[None]:
    stop = threading.Event()

    def run() -> None:
        while not stop.wait(interval):
            tick()

    thread = threading.Thread(target=run, name="sift-ticker", daemon=True)
    thread.start()
    try:
        yield
    finally:
        stop.set()
        thread.join(STOP_SECONDS)
