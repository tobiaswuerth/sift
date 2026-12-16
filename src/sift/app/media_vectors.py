from sift.api.events import Advanced, Noted, Phase, PhaseDone, PhaseStarted, Reporter
from sift.domain.text.embedding import embedded, read_as_media
from sift.domain.text.wording import counted
from sift.storage.database import Connection, reading, writing
from sift.storage.vector_meta import mark_read_as_text, read_as_text, vectors_held
from sift.storage.vectors import Pending, drop_vectors, embedded_chunks

READ_AT_ONCE = 16_384
SAID = "embedded again, as text: {} that a model may have read as a picture, a clip or a sound"


def read_again_as_text(connection: Connection, report: Reporter, read_at_once: int = READ_AT_ONCE) -> int:
    with reading(connection) as transaction:
        if read_as_text(transaction):
            return 0
        total = vectors_held(transaction)
    if total:
        report(PhaseStarted(Phase.CHECK, total))
    dropped, after, done = 0, 0, 0
    while held := _held(connection, after, read_at_once):
        media = [each.chunk for each in held if taken_as_media(each)]
        with writing(connection) as transaction:
            drop_vectors(transaction, media)
        dropped, done, after = dropped + len(media), done + len(held), held[-1].chunk
        report(Advanced(done))
    with writing(connection) as transaction:
        mark_read_as_text(transaction)
    if total:
        report(PhaseDone(done))
    if dropped:
        report(Noted(SAID.format(counted(dropped, "passage"))))
    return dropped


def _held(connection: Connection, after: int, most: int) -> list[Pending]:
    with reading(connection) as transaction:
        return embedded_chunks(transaction, after, most)


def taken_as_media(passage: Pending) -> bool:
    return read_as_media(embedded(passage.title, passage.text, first=passage.first))
