import http.client
import json
import re
from dataclasses import dataclass
from typing import cast

from sift.api.collections import Audience, SharedCollection
from sift.api.documents import Documents, GetDocuments
from sift.api.errors import InvalidRequestError, Problem, SiftError, StoreUnavailableError
from sift.api.sharing import (
    AUDIENCE_HEADER,
    SPOKEN_FOR,
    CandidatesFound,
    FindCandidates,
    ListShared,
    NamedMachine,
    SharedListed,
)
from sift.api.wire import CONTRACT, CONTRACT_HEADER, contract_text, encoded, understood
from sift.remote.lines import MOST_LINE, Voice, answer_of, reason_of, refusal
from sift.remote.pinned import WAITS, PinnedConnection, Resolve, Spoken, Waits, WithinDeadline, addresses

REACH_REMEDY = "start the home there so that it answers other machines, and let it through its firewall"
KEY_REMEDY = "connect again with the address that home prints now"
LOG_REMEDY = "see the log of the home there, and ask again"
CONTRACT_REMEDY = "update sift on both machines to the same version"
LISTING = Waits(connect=WAITS.connect, answer=30.0)
SEARCH_SECONDS = 120.0
READING_SECONDS = 60.0
BUDGET_SLACK_SECONDS = 10.0


@dataclass(frozen=True, slots=True)
class HomeRequest[A]:
    name: str
    request: object
    kind: type[A]
    waits: Waits


CONTRACT_TEXT = re.compile(r"[0-9]{1,9}(?:\.[0-9]{1,9}){0,9}")


def _unavailable(said: str, remedy: str) -> SiftError:
    return StoreUnavailableError(said, remedy, code=Problem.MACHINE_UNAVAILABLE)


def _quiet(_event: object) -> None:
    return None


def _named(machine: NamedMachine) -> str:
    return f"{machine.name} ({machine.address.address})"


def _spoken(machine: NamedMachine) -> Spoken:
    unresolved = f"{machine.name} ({{host}}) resolves to no address this Python can connect to"
    other = f"{machine.name} ({{address}}) shows another certificate than its key: not that machine"
    return Spoken(unresolved, other, REACH_REMEDY, KEY_REMEDY, _unavailable)


def _voice(machine: NamedMachine) -> Voice:
    named = _named(machine)
    unfinished, unreadable = f"{named} ended its answer unfinished", f"{named} answered what this sift cannot read"
    busy = f"{named} holds as many connections as it takes"
    return Voice(unfinished, unreadable, LOG_REMEDY, named, busy, "ask again in a moment")


def _contract(machine: NamedMachine, response: http.client.HTTPResponse) -> None:
    spoken = response.getheader(CONTRACT_HEADER) or ""
    if not spoken:
        raise _unavailable(f"{_named(machine)} answers as no home of sift does: it names no contract", KEY_REMEDY)
    parts = tuple(map(int, spoken.split("."))) if CONTRACT_TEXT.fullmatch(spoken) else ()
    if not understood(parts):
        said = f"{_named(machine)} runs a sift whose contract {spoken} this sift ({contract_text(CONTRACT)})"
        raise _unavailable(f"{said} cannot read", CONTRACT_REMEDY)


@dataclass(frozen=True, slots=True)
class HomesOverHttps:
    resolve: Resolve = addresses
    waits: Waits = LISTING
    slack: float = BUDGET_SLACK_SECONDS

    def listed(self, machine: NamedMachine, audience: Audience) -> tuple[SharedCollection, ...]:
        return self._asked(machine, audience, HomeRequest("shared", ListShared(), SharedListed, self.waits)).collections

    def candidates(self, machine: NamedMachine, request: FindCandidates, audience: Audience) -> CandidatesFound:
        if request.budget is None:
            waits = Waits(self.waits.connect, SEARCH_SECONDS, self.waits.clock)
        else:
            connect = min(self.waits.connect, request.budget)
            waits = Waits(connect, request.budget + self.slack, self.waits.clock)
        return self._asked(machine, audience, HomeRequest("candidates", request, CandidatesFound, waits))

    def documents(self, machine: NamedMachine, request: GetDocuments, audience: Audience) -> Documents:
        waits = Waits(self.waits.connect, READING_SECONDS, self.waits.clock)
        return self._asked(machine, audience, HomeRequest("get", request, Documents, waits))

    def _asked[A](self, machine: NamedMachine, audience: Audience, asked: "HomeRequest[A]") -> A:
        connection = PinnedConnection(machine.address, self.resolve, asked.waits, _spoken(machine))
        headers = {
            "Authorization": f"Bearer {machine.address.token}",
            "Content-Type": "application/json",
            AUDIENCE_HEADER: SPOKEN_FOR[audience],
        }
        try:
            connection.connect()
            cast("WithinDeadline", connection.sock).exchanged_within(asked.waits)
            connection.request("POST", f"/api/{asked.name}", json.dumps(encoded(asked.request)).encode(), headers)
            with connection.getresponse() as response:
                return self._answered(machine, response, asked.kind)
        except OSError as error:
            raise _unavailable(f"{_named(machine)} does not answer: {reason_of(error)}", REACH_REMEDY) from None
        except http.client.HTTPException as error:
            raise _unavailable(f"{_voice(machine).unreadable}: {reason_of(error)}", LOG_REMEDY) from None
        finally:
            connection.close()

    def _answered[A](self, machine: NamedMachine, response: http.client.HTTPResponse, kind: type[A]) -> A:
        if response.status == http.client.UNAUTHORIZED:
            raise InvalidRequestError(f"{_named(machine)} refuses the key", KEY_REMEDY, code=Problem.UNAUTHORIZED)
        if response.status != http.client.OK:
            raise refusal(response, MOST_LINE, _voice(machine))
        _contract(machine, response)
        return answer_of(kind, response, _quiet, MOST_LINE, _voice(machine))
