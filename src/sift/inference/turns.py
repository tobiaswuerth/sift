import threading
from collections.abc import Callable, Generator
from contextlib import AbstractContextManager, contextmanager, nullcontext
from dataclasses import dataclass, field

type Turn = Callable[[], AbstractContextManager[None]]


@dataclass(slots=True, eq=False)
class Turns:
    device: threading.Lock = field(default_factory=threading.Lock)
    tokenizer: threading.Lock = field(default_factory=threading.Lock)
    compiling: threading.Lock = field(default_factory=threading.Lock)
    called: threading.Condition = field(default_factory=threading.Condition)
    asking: int = 0

    @contextmanager
    def asked(self) -> Generator[None]:
        with self.called:
            self.asking += 1
        try:
            yield
        finally:
            with self.called:
                self.asking -= 1
                self.called.notify_all()

    def call(self, *, first: bool) -> AbstractContextManager[None]:
        return self.asked() if first else nullcontext()

    @contextmanager
    def held(self) -> Generator[None]:
        with self.device:
            yield

    @contextmanager
    def first(self) -> Generator[None]:
        with self.asked(), self.device:
            yield

    @contextmanager
    def after(self) -> Generator[None]:
        with self.called:
            self.called.wait_for(self._unasked)
        with self.device:
            yield

    @contextmanager
    def reading(self) -> Generator[None]:
        with self.tokenizer:
            yield

    def _unasked(self) -> bool:
        return self.asking == 0


def turned[T, R](turn: Turn, run: Callable[[T], R], given: T) -> R:
    with turn():
        return run(given)
