from collections.abc import Mapping
from typing import cast

from sift.api.collections import CollectionStatus, Counted, MachineStatus, SharedCollection, ShowStatus, Status
from sift.api.embedding import Embedded
from sift.api.errors import InvalidRequestError
from sift.api.indexing import IndexResult, Skipped
from sift.api.jobs import ServedJob
from sift.api.links import Unresolved
from sift.api.reindexing import Reindexed, ReindexFiles
from sift.api.requests import shown_value
from sift.api.wire import Json
from sift.interfaces.acts.acting import answered
from sift.interfaces.mcp.answers import ToolAnswer, said, with_notes
from sift.interfaces.mcp.schemas import Schema, schema_of
from sift.interfaces.mcp.tools import Tool, ToolRunning
from sift.storage.connections import SEPARATOR

MOST_FIELDS_LISTED = 200
MOST_UNREADABLE_LISTED = 100
RUNS_ON = "it runs on: collections lists it until it ends"
UNRESOLVED = (
    "also list the link targets no note answers to yet (`unresolved_targets`), most linked first, each with the "
    "documents linking it: the notes a vault still lacks"
)
COLLECTIONS = (
    "What the user's indexed collections hold, those agents may search: each one's folder, documents, passages and "
    "how many are embedded (searched by meaning), its front matter fields (to filter and sort by; taken from a "
    "sample of its documents) and links; the collections connected machines share, named machine:collection, "
    "searched with the rest and read by get and related; and the jobs that run or wait, such as a reindex. An "
    "inactive collection is not searched until the user activates it."
)
REINDEX = (
    "Read files again right after writing, changing or deleting them, so that searches find them as they are now; "
    "where their collection is embedded, every passage of it waiting for a vector is embedded too. Changes only "
    "sift's index, never a file. Says "
    "how each file went, or, if other work runs first, that its job runs on."
)


def _counted(contents: Counted) -> ToolAnswer:
    shown: ToolAnswer = {
        "documents": contents.documents,
        "passages": contents.chunks,
        "embedded": contents.embedded,
        **_fields(contents.fields),
        "links": contents.links,
        "unresolved": contents.unresolved,
    }
    if contents.unreadable:
        shown["unreadable"] = contents.unreadable
    if contents.unreadable_files:
        listed = contents.unreadable_files[:MOST_UNREADABLE_LISTED]
        shown["unreadable_files"] = [{"path": each.path, "problem": each.problem} for each in listed]
    return shown


def _collection(one: CollectionStatus) -> ToolAnswer:
    shown: ToolAnswer = {"name": one.name, "folder": one.folder}
    if not one.active:
        shown["active"] = False
    if isinstance(one.contents, Counted):
        return {**shown, **_counted(one.contents)}
    return {**shown, "problem": said(one.contents)}


def _fields(fields: tuple[str, ...]) -> ToolAnswer:
    shown: ToolAnswer = {"fields": list[Json](fields[:MOST_FIELDS_LISTED])}
    if len(fields) > MOST_FIELDS_LISTED:
        shown["more_fields"] = len(fields) - MOST_FIELDS_LISTED
    return shown


def _shared(machine: MachineStatus, one: SharedCollection) -> ToolAnswer:
    shown: ToolAnswer = {
        "name": f"{machine.name}{SEPARATOR}{one.name}",
        "machine": machine.name,
        "url": machine.url,
        "documents": one.documents,
        "passages": one.passages,
        "embedded": one.embedded,
    }
    return {**shown, **_fields(one.fields), "links": one.links, "unresolved": one.unresolved}


def _machine(machine: MachineStatus) -> list[Json]:
    if machine.problem is not None:
        return [{"machine": machine.name, "url": machine.url, "problem": said(machine.problem)}]
    return [_shared(machine, one) for one in machine.collections]


def _job(job: ServedJob, seen: frozenset[str]) -> ToolAnswer:
    shown: ToolAnswer = {
        "job": job.id,
        "command": job.command,
        "running": job.running,
        "seconds": round(job.seconds, 1),
    }
    if job.collection is not None and job.collection not in seen:
        return shown
    if job.collection is not None:
        shown["collection"] = job.collection
    if job.done is not None:
        shown["done"] = job.done
    return shown


def _unresolved(running: ToolRunning, names: object) -> ToolAnswer:
    found = answered(running.read("unresolved", {"collections": cast("Json", names)}), Unresolved)
    targets: list[Json] = [
        {"target": each.target, "documents": each.documents, "ids": list[Json](each.ids)} for each in found.targets
    ]
    shown: ToolAnswer = {"unresolved_targets": targets}
    if found.more:
        shown["more_unresolved"] = True
    return with_notes(shown, found.unsearched)


def _names_the_status_took(asked: Mapping[str, object]) -> list[str]:
    return cast("list[str]", asked.get("names", []))


def _collections(running: ToolRunning, arguments: Mapping[str, object]) -> Json:
    asked = dict(arguments)
    unresolved = asked.pop("unresolved", False)
    if not isinstance(unresolved, bool):
        said = f"unresolved is {shown_value(unresolved)}, not true or false"
        raise InvalidRequestError(said, "give unresolved as true or false", "unresolved")
    status = answered(running.read("status", cast("Json", asked)), Status)
    seen = frozenset(one.name for one in status.collections)
    shown: ToolAnswer = {
        "collections": [
            *(_collection(one) for one in status.collections),
            *(each for machine in status.machines for each in _machine(machine)),
        ],
        "jobs": [_job(job, seen) for job in running.jobs()],
    }
    names = _names_the_status_took(asked)
    here = [name for name in names if SEPARATOR not in name]
    if not unresolved or (names and not here):
        return shown
    return {**shown, **_unresolved(running, here)}


def _collections_schema() -> Schema:
    schema = schema_of(ShowStatus)
    properties = cast("Schema", schema["properties"])
    unresolved: Schema = {"type": "boolean", "default": False, "description": UNRESOLVED}
    return {**schema, "properties": {**properties, "unresolved": unresolved}}


def _files(indexed: IndexResult) -> ToolAnswer:
    files = list[Json]()
    for one in indexed.collections:
        for each in one.named:
            files.append({"id": each.id, "state": each.state, **({"note": each.note} if each.note else {})})
    skipped = tuple(one.outcome for one in indexed.collections if isinstance(one.outcome, Skipped))
    return with_notes({"files": files}, skipped)


def _reindex(running: ToolRunning, arguments: Mapping[str, object]) -> Json:
    started = running.job("reindex", cast("Json", dict(arguments)))
    if started.answer is None:
        return {"job": started.number, "running": True, "note": RUNS_ON}
    done = answered(started.answer, Reindexed)
    shown: ToolAnswer = {"job": started.number, **_files(done.indexed)}
    if done.embedded is not None:
        stored = (each.outcome for each in done.embedded.collections)
        shown["embedded"] = sum(each.stored for each in stored if isinstance(each, Embedded))
    return shown


COLLECTIONS_TOOL = Tool("collections", "Collections", COLLECTIONS, _collections_schema(), _collections, read_only=True)
REINDEX_TOOL = Tool("reindex", "Reindex", REINDEX, schema_of(ReindexFiles), _reindex, read_only=False)
