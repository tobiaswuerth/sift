from dataclasses import replace

from sift.api.board import HomeBoard, ShowBoard
from sift.interfaces.acts.acting import Act, Acting
from sift.interfaces.acts.jobs import seen_by, shown_job


def _board(acting: Acting, _request: ShowBoard) -> HomeBoard:
    board, seen = acting.board(), seen_by(acting)
    return replace(board, jobs=tuple(shown_job(job, seen) for job in board.jobs))


BOARD = Act("top", ShowBoard, HomeBoard, _board)
