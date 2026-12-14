from sift.api.links import FindMentions, FindSimilar
from sift.api.search import SearchHybrid, SearchKeywords, SearchResult, SearchVectors
from sift.app import mentions, query, search, similar, vsearch
from sift.app.related_elsewhere import searched_there
from sift.app.searching import Watching
from sift.interfaces.acts.acting import Act, Acting


def watching_of(acting: Acting) -> Watching:
    taken = (acting.report, acting.clock, acting.codes, acting.decoded, acting.audience, acting.readers_ahead)
    return Watching(*taken, acting.machines)


def _search(acting: Acting, request: SearchKeywords) -> SearchResult:
    return search.search(acting.settings.home, request, watching_of(acting))


def _vsearch(acting: Acting, request: SearchVectors) -> SearchResult:
    return vsearch.vsearch(acting.settings.home, request, acting.models(), watching=watching_of(acting))


def _query(acting: Acting, request: SearchHybrid) -> SearchResult:
    return query.query(acting.settings.home, request, acting.models(), watching=watching_of(acting))


def _mentions(acting: Acting, request: FindMentions) -> SearchResult:
    there = searched_there(acting.settings.home, request, acting.machines, acting.audience)
    return there or mentions.mentions(acting.settings.home, request, watching_of(acting))


def _similar(acting: Acting, request: FindSimilar) -> SearchResult:
    there = searched_there(acting.settings.home, request, acting.machines, acting.audience)
    return there or similar.similar(acting.settings.home, request, watching=watching_of(acting))


SEARCH = Act("search", SearchKeywords, SearchResult, _search)
VSEARCH = Act("vsearch", SearchVectors, SearchResult, _vsearch)
QUERY = Act("query", SearchHybrid, SearchResult, _query)
MENTIONS = Act("mentions", FindMentions, SearchResult, _mentions)
SIMILAR = Act("similar", FindSimilar, SearchResult, _similar)
