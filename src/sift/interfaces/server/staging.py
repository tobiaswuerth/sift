from collections.abc import Callable, Sequence
from contextlib import AbstractContextManager
from dataclasses import dataclass, replace
from functools import partial
from typing import TYPE_CHECKING

from sift.api.board import QueryState
from sift.api.collections import Audience, SharedCollection
from sift.api.documents import Documents, GetDocuments
from sift.api.links import FindMentions, FindSimilar, Links, ShowLinks
from sift.api.search import SearchResult
from sift.api.sharing import CandidatesFound, FindCandidates, NamedMachine
from sift.app.sharing import Machines
from sift.domain.codec.codes import Floats, Halves
from sift.interfaces.acts.acting import Acting
from sift.interfaces.server.board import Board

if TYPE_CHECKING:
    from sift.inference.models import Models
    from sift.inference.prepared import ModelsPrepared

type Stage = Callable[[QueryState], AbstractContextManager[None]]


@dataclass(frozen=True, slots=True)
class StagedMachines:
    machines: Machines
    stage: Stage

    def listed(self, machine: NamedMachine, audience: Audience) -> tuple[SharedCollection, ...]:
        return self.machines.listed(machine, audience)

    def introduced(self, machine: NamedMachine) -> tuple[SharedCollection, ...]:
        return self.machines.introduced(machine)

    def candidates(self, machine: NamedMachine, request: FindCandidates, audience: Audience) -> CandidatesFound:
        with self.stage(QueryState.ASKING):
            return self.machines.candidates(machine, request, audience)

    def documents(self, machine: NamedMachine, request: GetDocuments, audience: Audience) -> Documents:
        with self.stage(QueryState.ASKING):
            return self.machines.documents(machine, request, audience)

    def searched_from(
        self, machine: NamedMachine, request: FindSimilar | FindMentions, audience: Audience
    ) -> SearchResult:
        with self.stage(QueryState.ASKING):
            return self.machines.searched_from(machine, request, audience)

    def links(self, machine: NamedMachine, request: ShowLinks, audience: Audience) -> Links:
        with self.stage(QueryState.ASKING):
            return self.machines.links(machine, request, audience)


@dataclass(frozen=True, slots=True)
class StagedModels:
    models: "Models"
    stage: Stage

    @property
    def name(self) -> str:
        return self.models.name

    def prepare(self) -> "ModelsPrepared":
        return self.models.prepare()

    def prepare_many(self) -> "ModelsPrepared":
        return self.models.prepare_many()

    def prepare_ranker(self) -> "ModelsPrepared":
        return self.models.prepare_ranker()

    def encode(self, texts: Sequence[str], *, query: bool) -> Halves:
        with self.stage(QueryState.MODEL):
            return self.models.encode(texts, query=query)

    def rerank(self, query: str, texts: Sequence[str]) -> Floats:
        with self.stage(QueryState.MODEL):
            return self.models.rerank(query, texts)


def staged(acting: Acting, board: Board, number: int | None) -> Acting:
    if number is None:
        return acting
    stage: Stage = partial(board.staged, number)
    models = acting.models

    def staged_models() -> "Models":
        return StagedModels(models(), stage)

    return replace(acting, machines=StagedMachines(acting.machines, stage), models=staged_models)
