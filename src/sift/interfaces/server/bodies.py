import asyncio
import logging
from dataclasses import dataclass
from typing import cast

from starlette.requests import ClientDisconnect, Request
from starlette.types import Receive

from sift.api.errors import InvalidRequestError
from sift.api.outside_json import OutsideJsonError, read_outside_json

MOST_BODY = 1 << 20
MOST_DEPTH = 64
NO_JSON_REMEDY = "send the request as a JSON object"
LOGGER = "sift.server"
NO_JSON = InvalidRequestError("the request is no JSON", NO_JSON_REMEDY)
TOO_LARGE = InvalidRequestError(f"the request is longer than {MOST_BODY:,} bytes", "send a shorter request")
BODY_SECONDS = 30.0
SLOW = InvalidRequestError("the body of the request did not come in time", "send the request whole at once")
LEFT = InvalidRequestError("the client left before the body of its request came", "send the request whole")


def json_of(body: bytes) -> object:
    try:
        return read_outside_json(body, MOST_DEPTH)
    except OutsideJsonError as error:
        if error.refusal is None:
            raise
        raise InvalidRequestError(f"the request {error.refusal}", NO_JSON_REMEDY) from None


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
