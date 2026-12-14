from collections.abc import Iterator

from sift.api.events import Advanced, Phase, PhaseDone, PhaseStarted, Reporter
from sift.storage.database import Batches, Connection, reading
from sift.storage.keyword_beside import built, left
from sift.storage.keyword_order import order_due, ordered
from sift.storage.keywords import remade, remake_started, settle


def _made(connection: Connection, report: Reporter, batches: Batches, waiting: int, steps: Iterator[int]) -> None:
    if not waiting:
        return
    report(PhaseStarted(Phase.REMAKE, waiting))
    done = 0
    for done in steps:
        report(Advanced(done))
    report(PhaseDone(done))
    keywords_settled(connection, report, batches)


def keywords_remade(connection: Connection, report: Reporter, batches: Batches) -> None:
    _made(connection, report, batches, remake_started(connection), remade(connection, batches))


def ordered_when_due(connection: Connection, report: Reporter, batches: Batches) -> None:
    with reading(connection) as transaction:
        due = order_due(transaction)
    if due:
        report(PhaseStarted(Phase.ORDER, None))
        report(PhaseDone(ordered(connection)))
        keywords_remade(connection, report, batches)
    _made(connection, report, batches, left(connection), built(connection, batches))


def keywords_settled(connection: Connection, report: Reporter, batches: Batches) -> None:
    done, started = 0, False
    for done in settle(connection, batches):
        report(Advanced(done) if started else PhaseStarted(Phase.MERGE, None))
        started = True
    if started:
        report(PhaseDone(done))
