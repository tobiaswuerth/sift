from sift.api.links import Links, ListUnresolved, ShowLinks, Unresolved
from sift.app import links
from sift.app.related_elsewhere import links_there
from sift.interfaces.acts.acting import Act, Acting


def _links(acting: Acting, request: ShowLinks) -> Links:
    there = links_there(acting.settings.home, request, acting.machines, acting.audience)
    return there or links.links(acting.settings.home, request, audience=acting.audience)


def _unresolved(acting: Acting, request: ListUnresolved) -> Unresolved:
    return links.unresolved(acting.settings.home, request, audience=acting.audience)


LINKS = Act("links", ShowLinks, Links, _links)
UNRESOLVED = Act("unresolved", ListUnresolved, Unresolved, _unresolved)
