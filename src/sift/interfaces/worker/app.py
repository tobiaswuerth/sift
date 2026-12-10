import asyncio
import base64
import hmac
import json
from collections.abc import Awaitable, Callable, Mapping
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from functools import partial
from typing import cast
from urllib.parse import quote

from starlette.applications import Starlette
from starlette.datastructures import Headers
from starlette.middleware import Middleware
from starlette.requests import Request
from starlette.responses import JSONResponse, PlainTextResponse, Response
from starlette.routing import Route
from starlette.types import ASGIApp, Receive, Scope, Send

from sift.api.errors import ModelUnavailableError
from sift.api.wire import encoded
from sift.domain.arrays import floats
from sift.domain.text.decoding import encodable
from sift.domain.text.json_values import deeper_than
from sift.domain.text.scans import LONGEST
from sift.inference.loading import PageReading, Resting
from sift.inference.remote import BOARD, EMBED, INFO, MODEL_HEADER, MOST_TEXTS, OCR, RERANK
from sift.ingest.pages import fits_a_page
from sift.interfaces.server.app import CLOSING
from sift.interfaces.server.bodies import TOO_LONG_BODY, UnreadBody, body_of, drained
from sift.interfaces.worker.board import WorkBoard

MOST_BODY = 32 << 20
BODY_SECONDS = 300.0
REFUSED_BODY_SECONDS = 5.0
MOST_NESTING = 4
OCTETS = "application/octet-stream"
WRONG_KEY = "wrong key"
EMBED_SHAPE = 'send {"texts": [...], "query": false}'
RERANK_SHAPE = 'send {"query": "...", "texts": [...]}'
OCR_SHAPE = 'send {"picture": "<one page as a PNG, in base64>"}'
NOT_A_PAGE = f"send one page as an 8-bit RGB PNG at most {LONGEST:,} pixels a side, as sift pictures it"
TOO_LONG = f"send at most {MOST_BODY:,} bytes at a time"


@dataclass(frozen=True, slots=True, eq=False)
class Lent:
    token: str
    models: Resting
    said: Mapping[str, object]
    work: ThreadPoolExecutor
    refused_body_seconds: float
    pages: PageReading
    reading: ThreadPoolExecutor
    board: WorkBoard = field(default_factory=WorkBoard)

    @property
    def model(self) -> str:
        return str(self.said["model"])


@dataclass(frozen=True, slots=True)
class Admitting:
    app: ASGIApp
    lent: Lent

    async def __call__(self, scope: Scope, receive: Receive, send: Send) -> None:
        if scope["type"] == "http" and not self._authorized(Headers(scope=scope)):
            await drained(receive, self.lent.refused_body_seconds)
            await PlainTextResponse(WRONG_KEY, status_code=401, headers=dict(CLOSING))(scope, receive, send)
            return
        self.lent.board.heard(_client(scope))
        await self.app(scope, receive, send)

    def _authorized(self, headers: Headers) -> bool:
        given = (headers.get("authorization") or "").encode()
        return hmac.compare_digest(given, f"Bearer {self.lent.token}".encode())


def _texts(value: object) -> list[str] | None:
    if not isinstance(value, list):
        return None
    listed = cast("list[object]", value)
    texts = [each for each in listed if isinstance(each, str) and encodable(each)]
    return texts if len(texts) == len(listed) else None


async def _asked(request: Request) -> dict[str, object] | Response:
    body = await body_of(request, seconds=BODY_SECONDS, most=MOST_BODY)
    if isinstance(body, UnreadBody):
        return PlainTextResponse(TOO_LONG if body is TOO_LONG_BODY else body.error.message, status_code=body.status)
    try:
        text = body.decode()
        read = None if deeper_than(text, MOST_NESTING) else cast("object", json.loads(text))
    except ValueError:
        read = None
    return cast("dict[str, object]", read) if isinstance(read, dict) else {}


def _picture(value: object) -> bytes | None:
    if not isinstance(value, str):
        return None
    try:
        return base64.b64decode(value, validate=True)
    except ValueError:
        return None


def _too_many(texts: list[str]) -> Response | None:
    if len(texts) <= MOST_TEXTS:
        return None
    return PlainTextResponse(f"send at most {MOST_TEXTS:,} texts at a time, not {len(texts):,}", status_code=413)


def _client(scope: Scope) -> str:
    client = cast("tuple[str, int] | None", scope.get("client"))
    return "" if client is None else client[0]


async def _worked[T](lent: Lent, pool: ThreadPoolExecutor, kind: str, request: Request, run: Callable[[], T]) -> T:
    number = lent.board.asked(kind, _client(request.scope))
    done = False
    try:
        answer = await asyncio.wrap_future(pool.submit(partial(lent.board.running, number, run)))
        done = True
        return answer
    finally:
        lent.board.ended(number, done=done)


async def info_answered(lent: Lent, _request: Request) -> Response:
    return JSONResponse(dict(lent.said))


async def board_answered(lent: Lent, _request: Request) -> Response:
    return JSONResponse(encoded(lent.board.shown(lent.model)))


async def embed_answered(lent: Lent, request: Request) -> Response:
    asked = await _asked(request)
    if isinstance(asked, Response):
        return asked
    texts, query = _texts(asked.get("texts")), asked.get("query", False)
    if texts is None or not isinstance(query, bool):
        return PlainTextResponse(EMBED_SHAPE, status_code=400)
    refused = _too_many(texts)
    if refused is not None:
        return refused
    vectors = await _worked(lent, lent.work, "embed", request, partial(lent.models.encode, texts, query=query))
    return Response(vectors.tobytes(), media_type=OCTETS, headers={MODEL_HEADER: quote(lent.model, safe="")})


async def rerank_answered(lent: Lent, request: Request) -> Response:
    asked = await _asked(request)
    if isinstance(asked, Response):
        return asked
    query, texts = asked.get("query"), _texts(asked.get("texts"))
    if texts is None or not isinstance(query, str) or not encodable(query):
        return PlainTextResponse(RERANK_SHAPE, status_code=400)
    refused = _too_many(texts)
    if refused is not None:
        return refused
    scores = await _worked(lent, lent.work, "rerank", request, partial(lent.models.rerank, query, texts))
    return JSONResponse({"scores": floats(scores)})


async def ocr_answered(lent: Lent, request: Request) -> Response:
    asked = await _asked(request)
    if isinstance(asked, Response):
        return asked
    picture = _picture(asked.get("picture"))
    if picture is None:
        return PlainTextResponse(OCR_SHAPE, status_code=400)
    if not await asyncio.to_thread(fits_a_page, picture):
        return PlainTextResponse(NOT_A_PAGE, status_code=400)
    try:
        text = await _worked(lent, lent.reading, "read", request, partial(lent.pages.page_text, picture))
    except ModelUnavailableError as error:
        return PlainTextResponse(f"{error.message}; {error.remedy}", status_code=503)
    return JSONResponse({"text": text})


def worker_app(lent: Lent) -> Starlette:
    info: Callable[[Request], Awaitable[Response]] = partial(info_answered, lent)
    embed: Callable[[Request], Awaitable[Response]] = partial(embed_answered, lent)
    rerank: Callable[[Request], Awaitable[Response]] = partial(rerank_answered, lent)
    ocr: Callable[[Request], Awaitable[Response]] = partial(ocr_answered, lent)
    board: Callable[[Request], Awaitable[Response]] = partial(board_answered, lent)
    return Starlette(
        routes=[
            Route(INFO, info),
            Route(EMBED, embed, methods=["POST"]),
            Route(RERANK, rerank, methods=["POST"]),
            Route(OCR, ocr, methods=["POST"]),
            Route(BOARD, board),
        ],
        middleware=[Middleware(Admitting, lent=lent)],
    )
