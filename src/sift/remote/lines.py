import http.client
from collections.abc import Callable
from dataclasses import dataclass
from typing import cast

from sift.api.errors import InternalError, InvalidRequestError, Problem, SiftError, StoreUnavailableError
from sift.api.events import EVENT_KINDS, Event, Reporter
from sift.api.outside_json import MOST_ANSWER_DEPTH, OutsideJsonError, read_outside_json
from sift.api.wire import Json, decoded_error, read_answer

MOST_LINE_BYTES = 1 << 30


def reason_of(error: OSError | http.client.HTTPException) -> str:
    if isinstance(error, OSError):
        return error.strerror or str(error) or type(error).__name__
    return type(error).__name__


@dataclass(frozen=True, slots=True)
class Voice:
    unfinished: str
    unreadable: str
    log_remedy: str
    sender: str
    busy: str
    busy_remedy: str


def event_of(name: str, data: Json) -> Event | None:
    kind = EVENT_KINDS.get(name)
    return None if kind is None else read_answer(kind, data)


def _readable[**P, T](voice: Voice, decode: Callable[P, T], *given: P.args, **named: P.kwargs) -> T:
    try:
        return decode(*given, **named)
    except (InvalidRequestError, KeyError, ValueError, TypeError):
        raise InternalError(voice.unreadable, voice.log_remedy) from None


def _said(line: bytes, voice: Voice) -> dict[str, Json]:
    try:
        read = read_outside_json(line, MOST_ANSWER_DEPTH)
    except OutsideJsonError:
        read = None
    if not isinstance(read, dict):
        raise InternalError(voice.unreadable, voice.log_remedy)
    return cast("dict[str, Json]", read)


def refusal(response: http.client.HTTPResponse, longest: int, voice: Voice) -> SiftError:
    if response.status == http.client.SERVICE_UNAVAILABLE:
        return StoreUnavailableError(voice.busy, voice.busy_remedy, code=Problem.BUSY)
    said = _said(response.read(longest), voice)
    if "error" in said:
        return _readable(voice, decoded_error, said["error"])
    return InternalError(voice.unreadable, voice.log_remedy)


def _line(response: http.client.HTTPResponse, longest: int, voice: Voice) -> bytes:
    line = response.readline(longest + 1)
    if line and not line.endswith(b"\n"):
        longer = f"{voice.sender} sent a line longer than {longest:,} bytes"
        raise InternalError(longer if len(line) > longest else voice.unfinished, voice.log_remedy)
    return line


def answer_of[A](kind: type[A], response: http.client.HTTPResponse, report: Reporter, longest: int, voice: Voice) -> A:
    while line := _line(response, longest, voice):
        said = _said(line, voice)
        if "event" in said:
            event = _readable(voice, event_of, str(said["event"]), said.get("data"))
            if event is not None:
                report(event)
        elif "answer" in said:
            return _readable(voice, read_answer, kind, said["answer"])
        elif "error" in said:
            raise _readable(voice, decoded_error, said["error"])
    raise InternalError(voice.unfinished, voice.log_remedy)
