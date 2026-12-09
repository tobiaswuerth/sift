import asyncio
import json
import logging
import math
from dataclasses import dataclass
from typing import cast

from starlette.requests import ClientDisconnect, Request
from starlette.types import Receive

from sift.api.errors import InvalidRequestError
from sift.domain.text.json_values import deeper_than

MOST_BODY = 1 << 20
MOST_DEPTH = 64
NO_JSON_REMEDY = "send the request as a JSON object"
LOGGER = "sift.server"
NO_JSON = InvalidRequestError("the request is no JSON", NO_JSON_REMEDY)
TOO_LARGE = InvalidRequestError(f"the request is longer than {MOST_BODY:,} bytes", "send a shorter request")
BODY_SECONDS = 30.0
SLOW = InvalidRequestError("the body of the request did not come in time", "send the request whole at once")
LEFT = InvalidRequestError("the client left before the body of its request came", "send the request whole")


def _no_number(name: str) -> object:
    raise InvalidRequestError(f"the request holds {name}, which is no JSON number", NO_JSON_REMEDY)


def _finite(text: str) -> float:
    number = float(text)
    if not math.isfinite(number):
        _no_number(text[:40])
    return number


def _given_once(pairs: list[tuple[str, object]]) -> dict[str, object]:
    held = dict[str, object]()
    for key, value in pairs:
        if key in held:
            raise InvalidRequestError(f"the request gives the key {key[:40]!r} twice", NO_JSON_REMEDY)
        held[key] = value
    return held


def json_of(body: bytes) -> object:
    text = body.decode()
    if deeper_than(text, MOST_DEPTH):
        raise InvalidRequestError(f"the request is nested more than {MOST_DEPTH} deep", NO_JSON_REMEDY)
    return cast(
        "object", json.loads(text, parse_float=_finite, parse_constant=_no_number, object_pairs_hook=_given_once)
    )


@dataclass(frozen=True, slots=True)
class UnreadBody:
    status: int
    error: InvalidRequestError


TOO_LONG_BODY, SLOW_BODY, LEFT_BODY = UnreadBody(413, TOO_LARGE), UnreadBody(408, SLOW), UnreadBody(400, LEFT)


async def body_of(request: Request, *, seconds: float, most: int = MOST_BODY) -> bytes | UnreadBody:
    read = bytearray()
    try:
        async with asyncio.timeout(seconds):
            async for chunk in request.stream():
                read += chunk
                if len(read) > most:
                    return TOO_LONG_BODY
    except TimeoutError:
        return SLOW_BODY
    except ClientDisconnect:
        logging.getLogger(LOGGER).info(LEFT.message)
        return LEFT_BODY
    return bytes(read)


async def drained(receive: Receive, seconds: float) -> None:
    try:
        async with asyncio.timeout(seconds):
            message = await receive()
            while cast("bool", message.get("more_body", False)):
                message = await receive()
    except TimeoutError:
        return
