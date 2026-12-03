from collections.abc import Iterable
from pathlib import Path

from sift.api.collections import TitleFrom
from sift.domain.text.documents import Again, Outcome, Refused
from sift.ingest.readers import ToRead
from sift.ingest.sandbox import Lull, Patience, Reply

PATIENT = Patience(base_seconds=120.0, bytes_a_second=1e12)
HASTY = Patience(base_seconds=2.0, again_base_seconds=1.0, bytes_a_second=1e12)
HASTY_THEN_PATIENT = Patience(base_seconds=2.0, bytes_a_second=1e12)
STEPPED = Patience(base_seconds=10.0, again_base_seconds=5.0, bytes_a_second=1e12)
STEP_SECONDS = 5.0


def asked(*paths: Path | str) -> list[ToRead]:
    return [ToRead(Path(path), 10, 1 << 20, None, TitleFrom.HEADING) for path in paths]


def sized(*sizes: tuple[str, int]) -> list[ToRead]:
    return [ToRead(Path(name), size, 1 << 20, None, TitleFrom.HEADING) for name, size in sizes]


def read(*names: str) -> Refused:
    return Refused(names[0], Again.NEVER)


def stepped(answers: Iterable[Reply[Outcome] | Lull], now: list[float]) -> list[tuple[float, Reply[Outcome]]]:
    found: list[tuple[float, Reply[Outcome]]] = []
    for each in answers:
        if each is Lull.NOTHING_HEARD:
            now[0] += STEP_SECONDS
        elif not isinstance(each, Lull):
            found.append((now[0], each))
    return found
