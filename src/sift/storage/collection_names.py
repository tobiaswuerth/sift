import re

from sift.api.errors import InvalidRequestError

NAME = re.compile(r"\w[\w.-]*")
MOST_NAME = 100
PORTS = (*"0123456789", "\N{SUPERSCRIPT ONE}", "\N{SUPERSCRIPT TWO}", "\N{SUPERSCRIPT THREE}")
DEVICES = frozenset({"con", "prn", "aux", "nul", *(f"{kind}{port}" for kind in ("com", "lpt") for port in PORTS)})


def name_refusal(name: str, kind: str) -> InvalidRequestError | None:
    if not NAME.fullmatch(name):
        remedy = "name it with letters, digits, '_', '-' and '.', starting with a letter, a digit or '_'"
        return InvalidRequestError(f"{name!r} is no {kind} name", remedy)
    if len(name) > MOST_NAME:
        said = f"a {kind} name of {len(name):,} characters is too long"
        return InvalidRequestError(said, f"name it with at most {MOST_NAME} characters")
    return None


def collection_name_refusal(name: str) -> InvalidRequestError | None:
    if refused := name_refusal(name, "collection"):
        return refused
    if name.split(".", 1)[0].casefold() in DEVICES:
        said = f"{name!r} is no collection name: Windows keeps it for a device"
        return InvalidRequestError(said, "choose another name, e.g. one ending in _notes")
    return None
