import threading
from collections.abc import Collection
from dataclasses import dataclass, field

FEWEST_MISSED_PINGS = 2


@dataclass(frozen=True, slots=True)
class Pulse:
    missed: int = 0
    reason: str = ""
    knows_pings: bool = True


def never_silent(_address: str) -> str | None:
    return None


@dataclass(slots=True, eq=False)
class Pulses:
    lock: threading.Lock = field(default_factory=threading.Lock)
    heard: dict[str, Pulse] = field(default_factory=dict[str, Pulse])

    def answered(self, address: str, *, knows_pings: bool = True) -> None:
        with self.lock:
            self.heard[address] = Pulse(knows_pings=knows_pings)

    def missed(self, address: str, reason: str) -> None:
        with self.lock:
            self.heard[address] = Pulse(self._of(address).missed + 1, reason)

    def forget(self, address: str) -> None:
        with self.lock:
            self.heard.pop(address, None)

    def kept(self, addresses: Collection[str]) -> None:
        with self.lock:
            for address in self.heard.keys() - set(addresses):
                del self.heard[address]

    def knows_pings(self, address: str) -> bool:
        with self.lock:
            return self._of(address).knows_pings

    def silence(self, address: str) -> str | None:
        with self.lock:
            pulse = self._of(address)
        if pulse.missed < FEWEST_MISSED_PINGS:
            return None
        return f"has not answered the last {pulse.missed} pings: {pulse.reason}"

    def _of(self, address: str) -> Pulse:
        return self.heard.get(address, Pulse())
