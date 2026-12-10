from sift.api.board import ClientShown, HomeBoard, PeerShown, QueryShown, QueryState, WorkerBoard, WorkShown
from sift.api.collections import (
    Audience,
    CollectionAdded,
    CollectionChanged,
    CollectionRemoved,
    CollectionsSwitched,
    CollectionStatus,
    Counted,
    MachineStatus,
    SharedCollection,
    Status,
    StoreMoved,
    StoresMoved,
    TitleFrom,
    Unavailable,
    UnreadableFile,
)
from sift.api.documents import Documents, DocumentText
from sift.api.embedding import CollectionEmbedded, Embedded, EmbedResult
from sift.api.errors import Problem
from sift.api.indexing import CollectionIndexed, FileIndexed, Indexed, IndexResult, Skipped
from sift.api.jobs import ServedJob
from sift.api.links import LinkIn, LinkingLine, LinkOut, Links, Target, Unresolved
from sift.api.notices import Notice
from sift.api.search import Hit, SearchResult
from sift.api.sharing import (
    CandidatesFound,
    CollectionsShared,
    MachineConnected,
    MachineDisconnected,
    SharedCandidate,
    SharedListed,
)
from sift.interfaces.cli.context import Answer

HOME_BOARD = HomeBoard(
    (QueryShown("search", QueryState.ASKING, Audience.AGENTS),),
    3,
    1,
    (PeerShown("laptop", "https://192.0.2.7:8767", 1, 0.003, 4.0, "timed out", pinged=False),),
    PeerShown("workstation", "https://192.0.2.8:8766", round_trip=0.002, heard=2.0),
    (ServedJob(3, "index", running=True, seconds=1.5, watched=False, collection="notes", done=2),),
)
WORKER_BOARD = WorkerBoard(
    "an/embedder",
    resting=True,
    work=(WorkShown("embed", running=True, asked_by="192.0.2.7"),),
    done=4,
    failed=1,
    clients=(ClientShown("192.0.2.7", 3.0),),
)

UNSEARCHED = Notice(Problem.BUSY, "the store is busy", "wait, then ask again", "papers")
SAMPLES: dict[str, Answer] = {
    "top": HOME_BOARD,
    "add": CollectionAdded(
        "notes",
        "/data/notes",
        "/home/.sift/collections/notes.sqlite",
        TitleFrom.HEADING,
        vault=True,
        follow_links=False,
    ),
    "add again": CollectionChanged(
        "notes", TitleFrom.NAME, follow_links=True, agents=False, retitled=2, to_embed=1, index_again=True
    ),
    "rm": CollectionRemoved("diary", "/home/.sift/collections/diary.sqlite", 3, None, ("/s/diary.sqlite-wal",)),
    "rm unread": CollectionRemoved(
        "diary", "/home/.sift/collections/diary.sqlite", None, Notice(Problem.STORE_DAMAGED, "it is damaged", "move it")
    ),
    "move": StoresMoved(
        (StoreMoved("diary", "/s/diary.sqlite", "/t/diary.sqlite", copied=True, left=("/s/diary.sqlite-shm",)),),
        ("notes",),
    ),
    "activate": CollectionsSwitched(active=True, changed=("diary",), already=()),
    "deactivate": CollectionsSwitched(active=False, changed=("diary",), already=("notes",)),
    "share": CollectionsShared(shared=True, changed=("diary",), already=()),
    "unshare": CollectionsShared(shared=False, changed=(), already=("notes",)),
    "connect": MachineConnected("laptop", "https://laptop:8767", (SharedCollection("diary", 2, 5, 5, "a-model"),)),
    "disconnect": MachineDisconnected("laptop"),
    "shared": SharedListed((SharedCollection("diary", 2, 5, 5, "a-model"), SharedCollection("notes", 1, 1))),
    "candidates": CandidatesFound(
        (SharedCandidate("notes/a.md", "notes", "a.md", "A", 1, 3, 0.5, "the text", {"year": 2024}, 0.25),),
        "a-model",
        1,
        cut=True,
        deepest=40,
        left_out=(Notice(Problem.BUSY, "the store is busy", "wait, then ask again", "papers"),),
    ),
    "status": Status(
        "/home/.sift",
        (
            CollectionStatus(
                "notes",
                "/data/notes",
                "/home/.sift/collections/notes.sqlite",
                Counted(3, 7, 4096, 1, (UnreadableFile("bad.pdf", "no text"),), 2, 1, 5, "a-model", ("year",)),
            ),
            CollectionStatus(
                "papers",
                "/data/papers",
                "/home/.sift/collections/papers.sqlite",
                Unavailable(Problem.STORE_MISSING, "gone", "add it"),
                active=False,
            ),
        ),
        (
            MachineStatus("laptop", "https://laptop:8767", (SharedCollection("diary", 2, 5, 5, "a-model"),)),
            MachineStatus("desk", "https://desk:8767", (), Notice(Problem.MACHINE_UNAVAILABLE, "away", "start it")),
        ),
    ),
    "index": IndexResult(
        (
            CollectionIndexed("notes", Indexed(3, 1, 1, 0, 1)),
            CollectionIndexed("papers", Skipped(Problem.FOLDER_MISSING, "gone", "add it")),
        )
    ),
    "index files": IndexResult(
        (
            CollectionIndexed(
                "notes",
                Indexed(2, 0, 1, 0, 1),
                (
                    FileIndexed("notes/rl.md", "changed"),
                    FileIndexed("notes/scan.pdf", "unreadable", "no text"),
                    FileIndexed("notes/locked.md", "unreadable", "Access is denied", Problem.OS),
                ),
            ),
        )
    ),
    "embed": EmbedResult(
        (
            CollectionEmbedded("notes", Embedded(7, 0)),
            CollectionEmbedded("papers", Skipped(Problem.STORE_MISSING, "gone", "add it")),
        )
    ),
    "get": Documents(
        (DocumentText("notes/a.md", "A", "# A\n", {"year": 2024}),),
        (
            Notice(
                Problem.UNKNOWN_DOCUMENT,
                "no note or document 'notes/b.md'",
                "take the id from a search result",
                id="notes/b.md",
            ),
        ),
    ),
    "search": SearchResult(
        (Hit("notes/a.md", "notes", "a.md", "A", 1, 2, 1.5, "# A", ("copy/a.md",), {"year": 2024}),),
        1,
        (UNSEARCHED,),
        partial=True,
        ruled_out=1,
        left_out=(Notice(Problem.NOT_EMBEDDED, "1 document has no vectors: searched by keyword alone", None, "notes"),),
        more=True,
        loosened=True,
        ranked_anew=True,
        scored_by="keywords",
    ),
    "links": Links(
        "notes/a.md",
        "A",
        (LinkOut(3, "B", "org", "Intro", "name", "notes/b.md", "B", (), None),),
        (LinkIn("notes/c.md", "C", (LinkingLine(4, None, "see [[A]]"),), None),),
        (UNSEARCHED,),
        more=True,
    ),
    "unresolved": Unresolved((Target("Missing", 2, ("notes/a.md", "notes/c.md")),), (UNSEARCHED,), more=True),
}
