from dataclasses import dataclass, field
from typing import override

from sift.storage.readers import FEWEST_ROWS_AHEAD, ReaderAllowance

MANY = 2 * FEWEST_ROWS_AHEAD
KESTRELS = {f"notes/n{at:02d}.md": f"# Note {at}\n\nThe kestrel {at} hovers.\n" for at in range(MANY)}


@dataclass(eq=False, slots=True)
class Counted(ReaderAllowance):
    asked: list[int] = field(default_factory=list[int])

    @override
    def granted(self, count: int) -> bool:
        self.asked.append(count)
        return ReaderAllowance.granted(self, count)
