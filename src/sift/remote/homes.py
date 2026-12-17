import http.client
import json
import re
from dataclasses import dataclass, field, replace

from sift.api.collections import Audience, SharedCollection
from sift.api.documents import Documents, GetDocuments
from sift.api.errors import InvalidRequestError, Problem, SiftError, StoreUnavailableError
from sift.api.links import FindMentions, FindSimilar, Links, ShowLinks
from sift.api.search import Options, SearchResult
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
from sift.remote.lines import MOST_LINE_BYTES, Voice, answer_of, reason_of, refusal
from sift.remote.pinned import WAITS, GivenUpError, PinnedConnection, Resolve, Spoken, Waits, addresses
from sift.remote.pulses import Pulses, never_silent

REACH_REMEDY = "start the home there so that it answers other machines, and let it through its firewall"
KEY_REMEDY = "connect again with the address that home prints now"
LOG_REMEDY = "see the log of the home there, and ask again"
CONTRACT_REMEDY = "update sift on both machines to the same version"
ASKED_SECONDS = 30.0
GIVEN_BUDGET_SECONDS = 25.0
BUDGET_SLACK_SECONDS = 5.0
LISTING = Waits(connect=WAITS.connect, answer=ASKED_SECONDS)


@dataclass(frozen=True, slots=True)
class HomeRequest[A]:
    name: str
    request: object
    kind: type[A]
    waits: Waits
    watched: bool = True


CONTRACT_TEXT = re.compile(r"[0-9]{1,9}(?:\.[0-9]{1,9}){0,9}")


def _unavailable(said: str, remedy: str) -> SiftError:
    return StoreUnavailableError(said, remedy, code=Problem.MACHINE_UNAVAILABLE)


def _unheard(machine: NamedMachine, silence: str) -> SiftError:
    return _unavailable(f"{_named(machine)} {silence}", REACH_REMEDY)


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
    if not CONTRACT_TEXT.fullmatch(spoken):
        raise _unavailable(f"{_named(machine)} answers as no home of sift does: it names no contract", KEY_REMEDY)
    parts = tuple(map(int, spoken.split(".")))
    if not understood(parts):
        said = f"{_named(machine)} runs a sift whose contract {spoken} this sift ({contract_text(CONTRACT)})"
        raise _unavailable(f"{said} cannot read", CONTRACT_REMEDY)


@dataclass(frozen=True, slots=True)
class HomesOverHttps:
    resolve: Resolve = addresses
    waits: Waits = LISTING
    slack: float = BUDGET_SLACK_SECONDS
    pulses: Pulses = field(default_factory=Pulses)

    def listed(self, machine: NamedMachine, audience: Audience) -> tuple[SharedCollection, ...]:
        return self._asked(machine, audience, HomeRequest("shared", ListShared(), SharedListed, self.waits)).collections

    def introduced(self, machine: NamedMachine) -> tuple[SharedCollection, ...]:
        asked = HomeRequest("shared", ListShared(), SharedListed, self.waits, watched=False)
        listed = self._asked(machine, Audience.PEOPLE, asked).collections
        self.pulses.forget(machine.address.address)
        return listed

    def candidates(self, machine: NamedMachine, request: FindCandidates, audience: Audience) -> CandidatesFound:
        given, waits = self._within_budget(request)
        return self._asked(machine, audience, HomeRequest("candidates", given, CandidatesFound, waits))

    def documents(self, machine: NamedMachine, request: GetDocuments, audience: Audience) -> Documents:
        return self._asked(machine, audience, HomeRequest("get", request, Documents, self.waits))

    def searched_from(
        self, machine: NamedMachine, request: FindSimilar | FindMentions, audience: Audience
    ) -> SearchResult:
        name = "similar" if isinstance(request, FindSimilar) else "mentions"
        given, waits = self._within_budget(request)
        return self._asked(machine, audience, HomeRequest(name, given, SearchResult, waits))

    def links(self, machine: NamedMachine, request: ShowLinks, audience: Audience) -> Links:
        return self._asked(machine, audience, HomeRequest("links", request, Links, self.waits))

    def _within_budget[R: Options](self, request: R) -> tuple[R, Waits]:
        budget = GIVEN_BUDGET_SECONDS if request.budget is None else request.budget
        most = budget + self.slack
        return replace(request, budget=budget), Waits(min(self.waits.connect, most), most, self.waits.clock)

    def _asked[A](self, machine: NamedMachine, audience: Audience, asked: "HomeRequest[A]") -> A:
        silence = self.pulses.silence if asked.watched else never_silent
        silent = silence(machine.address.address)
        if silent is not None:
            raise _unheard(machine, silent)
        connection = PinnedConnection(machine.address, self.resolve, asked.waits, _spoken(machine), silence)
        headers = {
            "Authorization": f"Bearer {machine.address.token}",
            "Content-Type": "application/json",
            AUDIENCE_HEADER: SPOKEN_FOR[audience],
        }
        try:
            connection.opened()
            connection.request("POST", f"/api/{asked.name}", json.dumps(encoded(asked.request)).encode(), headers)
            with connection.getresponse() as response:
                return self._answered(machine, response, asked.kind)
        except GivenUpError as error:
            raise _unheard(machine, str(error)) from None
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
            raise refusal(response, MOST_LINE_BYTES, _voice(machine))
        _contract(machine, response)
        return answer_of(kind, response, _quiet, MOST_LINE_BYTES, _voice(machine))
