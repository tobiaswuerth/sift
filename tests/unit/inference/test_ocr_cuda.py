from collections.abc import Generator
from contextlib import contextmanager
from dataclasses import dataclass, field

from sift.inference.ocr_cuda import CudaGraphs, Stream, graphed


@dataclass(slots=True)
class FakeStream:
    name: str
    waited: list[str] = field(default_factory=list[str])

    def wait_stream(self, stream: Stream, /) -> None:
        assert isinstance(stream, FakeStream)
        self.waited.append(stream.name)


@dataclass(slots=True)
class FakeGraph:
    replays: int = 0

    def replay(self) -> None:
        self.replays += 1


@dataclass(slots=True)
class FakeCuda:
    main: FakeStream = field(default_factory=lambda: FakeStream("main"))
    side: FakeStream = field(default_factory=lambda: FakeStream("side"))
    graph: FakeGraph = field(default_factory=FakeGraph)
    now: str = "main"
    capturing: bool = False

    @contextmanager
    def on(self, stream: object) -> Generator[object]:
        assert isinstance(stream, FakeStream)
        self.now = stream.name
        try:
            yield stream
        finally:
            self.now = "main"

    @contextmanager
    def capture(self, graph: object) -> Generator[object]:
        assert graph is self.graph
        self.capturing = True
        try:
            yield graph
        finally:
            self.capturing = False

    def api(self) -> CudaGraphs:
        return CudaGraphs(lambda: self.side, lambda: self.main, self.on, lambda: self.graph, self.capture)


def test_a_step_is_warmed_on_a_side_stream_captured_once_and_then_replayed_as_its_graph() -> None:
    cuda, ran = FakeCuda(), list[tuple[str, bool]]()
    replay = graphed(lambda: ran.append((cuda.now, cuda.capturing)), cuda.api())
    assert ran == [("side", False), ("main", True)]
    assert (cuda.side.waited, cuda.main.waited) == (["main"], ["side"])
    replay()
    replay()
    assert (len(ran), cuda.graph.replays) == (2, 2)
