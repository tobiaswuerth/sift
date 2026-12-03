from pathlib import Path

from sift.api.collections import TitleFrom
from sift.domain.text.documents import Again, Refused
from sift.ingest.readers import ToRead
from sift.ingest.sandbox import Patience

PATIENT = Patience(base_seconds=120.0, bytes_a_second=1e12)
HASTY = Patience(base_seconds=2.0, bytes_a_second=1e12)


def asked(*paths: Path | str) -> list[ToRead]:
    return [ToRead(Path(path), 10, 1 << 20, None, TitleFrom.HEADING) for path in paths]


def read(*names: str) -> Refused:
    return Refused(names[0], Again.NEVER)
