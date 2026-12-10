from collections.abc import Mapping
from dataclasses import dataclass
from types import MappingProxyType
from typing import Annotated, Literal

from sift.api.collections import MOST_NAMED, Audience, SharedCollection
from sift.api.described import LISTED, NAME_LENGTH, TEXT_LENGTH, Bounds, Help, Length
from sift.api.fields import Fields
from sift.api.notices import Notice
from sift.api.requests import Request
from sift.api.search import CANDIDATES, MOST_HITS, Options
from sift.api.serving import SHARE_PORT, AddressWording, MachineAddress

ADDRESS_LENGTH = Length(1, 2_000)
AUDIENCE_HEADER = "Sift-Audience"
HEARD: Mapping[str, Audience] = MappingProxyType({"people": Audience.REMOTE_PEOPLE, "agents": Audience.REMOTE_AGENTS})
SPOKEN_FOR: Mapping[Audience, str] = MappingProxyType({Audience.PEOPLE: "people", Audience.AGENTS: "agents"})
CONNECTED_ADDRESS = AddressWording(
    "the address is no address a home that shares collections prints",
    "give the https://<key>@<machine>:<port> address the home that shares collections prints",
    "address",
    SHARE_PORT,
)


@dataclass(frozen=True, slots=True)
class ShareCollections(Request):
    names: Annotated[
        tuple[str, ...],
        Help("the collections other machines may search, once this home answers them"),
        Bounds(1, MOST_NAMED),
        NAME_LENGTH,
    ]


@dataclass(frozen=True, slots=True)
class UnshareCollections(Request):
    names: Annotated[
        tuple[str, ...], Help("the collections other machines may search no more"), Bounds(1, MOST_NAMED), NAME_LENGTH
    ]


@dataclass(frozen=True, slots=True)
class CollectionsShared:
    shared: bool
    changed: tuple[str, ...]
    already: tuple[str, ...]


@dataclass(frozen=True, slots=True)
class ConnectMachine(Request):
    name: Annotated[str, Help("the name to search its collections by, as NAME:COLLECTION"), NAME_LENGTH]
    address: Annotated[
        str, Help("the https://<key>@<machine>:<port> address the home that shares collections prints"), ADDRESS_LENGTH
    ]


@dataclass(frozen=True, slots=True)
class MachineConnected:
    name: str
    url: str
    collections: tuple[SharedCollection, ...]


@dataclass(frozen=True, slots=True)
class DisconnectMachine(Request):
    name: Annotated[str, Help("the machine to search no more"), NAME_LENGTH]


@dataclass(frozen=True, slots=True)
class MachineDisconnected:
    name: str


@dataclass(frozen=True, slots=True)
class ListShared(Request):
    pass


@dataclass(frozen=True, slots=True)
class SharedListed:
    collections: tuple[SharedCollection, ...]


@dataclass(frozen=True, slots=True)
class NamedMachine:
    name: str
    address: MachineAddress


LEFT_OUT = "collections to leave out when none are named: those the asking machine deactivated"
type CandidateMode = Literal["hybrid", "keyword", "semantic"]
MODES = "hybrid: passages for the asker to rerank, with their cosines; keyword or semantic: the best by their own score"


@dataclass(frozen=True, slots=True)
class FindCandidates(Options):
    query: Annotated[str, Help("what to find, as a search asks it"), TEXT_LENGTH]
    mode: Annotated[CandidateMode, Help(MODES)] = "hybrid"
    candidates: Annotated[int, Help(CANDIDATES), Bounds(1, MOST_HITS)] = 40
    left_out: Annotated[tuple[str, ...], Help(LEFT_OUT), LISTED, NAME_LENGTH] = ()


@dataclass(frozen=True, slots=True)
class SharedCandidate:
    id: str
    collection: str
    path: str
    title: str
    first_line: int
    last_line: int
    score: float
    text: str | None
    fields: Fields
    cosine: float | None = None


@dataclass(frozen=True, slots=True)
class CandidatesFound:
    found: tuple[SharedCandidate, ...]
    model: str | None
    searched: int
    cut: bool = False
    deepest: int = 0
    left_out: tuple[Notice, ...] = ()
    ruled_out: int = 0
