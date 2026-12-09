import threading
from dataclasses import dataclass, field

from tests.waits import joined, paused
from tests.workers import counted


@dataclass
class Answering:
    tasks: set[str] = field(default_factory=lambda: {"answering"})
    total_requests: int = 4


def test_a_worker_s_requests_are_counted_once_none_is_still_being_answered() -> None:
    state = Answering()

    def answered() -> None:
        paused(0.2)
        state.total_requests = 5
        state.tasks.clear()

    finishing = threading.Thread(target=answered)
    finishing.start()
    try:
        assert counted(state) == 5
    finally:
        joined(finishing, 30)
