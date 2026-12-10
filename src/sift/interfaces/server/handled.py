import json
from collections.abc import Callable, Mapping
from dataclasses import dataclass
from types import MappingProxyType

from sift.api.wire import decoded, encoded
from sift.interfaces.acts import collections, indexing, jobs, links, searching, sharing, watching
from sift.interfaces.acts.acting import Act, Acting


@dataclass(frozen=True, slots=True)
class Handled:
    run: Callable[[Acting, object], object]
    writes: bool
    kept: Callable[[object], str] | None = None
    alone: bool = False
    reads_stores: bool = True


def handled[R, A](
    act: Act[R, A], *, kept: bool = False, alone: bool = False, reads_stores: bool = True
) -> tuple[str, Handled]:
    def run(acting: Acting, data: object) -> A:
        return act.run(acting, decoded(act.request, data))

    def key(data: object) -> str:
        return json.dumps([act.name, encoded(decoded(act.request, data))], sort_keys=True)

    return act.name, Handled(run, act.writes, key if kept else None, alone=alone, reads_stores=reads_stores)


HANDLED: Mapping[str, Handled] = MappingProxyType(
    dict(
        (
            handled(collections.ADD),
            handled(collections.REMOVE, alone=True),
            handled(collections.MOVE, alone=True),
            handled(collections.ACTIVATE),
            handled(collections.DEACTIVATE),
            handled(sharing.SHARE),
            handled(sharing.UNSHARE),
            handled(sharing.CONNECT),
            handled(sharing.DISCONNECT),
            handled(indexing.INDEX),
            handled(indexing.EMBED),
            handled(collections.STATUS),
            handled(collections.GET),
            handled(searching.SEARCH, kept=True),
            handled(searching.VSEARCH, kept=True),
            handled(searching.QUERY, kept=True),
            handled(searching.MENTIONS, kept=True),
            handled(searching.SIMILAR, kept=True),
            handled(links.LINKS),
            handled(links.UNRESOLVED),
            handled(jobs.JOBS, reads_stores=False),
            handled(watching.BOARD, reads_stores=False),
        )
    )
)


def for_agents(served: Mapping[str, Handled]) -> Mapping[str, Handled]:
    return MappingProxyType({**served, **dict((handled(indexing.REINDEX),))})


def for_pages(served: Mapping[str, Handled]) -> Mapping[str, Handled]:
    return MappingProxyType({**served, **dict((handled(collections.BROWSE),))})
