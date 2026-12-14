from collections.abc import Callable
from contextlib import AbstractContextManager
from dataclasses import dataclass
from typing import Protocol, cast

import torch
from torch.nn.attention.varlen import varlen_attn

from sift.inference.ocr_engine import DecodeSteps, Runner, as_is
from sift.inference.ocr_slots import Spans

type Capture = Callable[[object], AbstractContextManager[object]]


class Stream(Protocol):
    def wait_stream(self, stream: "Stream", /) -> None: ...


class Graph(Protocol):
    def replay(self) -> None: ...


@dataclass(frozen=True, slots=True)
class CudaGraphs:
    stream: Callable[[], Stream]
    current: Callable[[], Stream]
    on: Capture
    graph: Callable[[], Graph]
    capture: Capture


CUDA_GRAPHS = CudaGraphs(
    cast("Callable[[], Stream]", torch.cuda.Stream),
    cast("Callable[[], Stream]", torch.cuda.current_stream),
    cast("Capture", torch.cuda.stream),
    cast("Callable[[], Graph]", torch.cuda.CUDAGraph),
    cast("Capture", torch.cuda.graph),
)


def graphed(step: DecodeSteps, graphs: CudaGraphs = CUDA_GRAPHS) -> DecodeSteps:
    warming = graphs.stream()
    warming.wait_stream(graphs.current())
    with graphs.on(warming):
        step()
    graphs.current().wait_stream(warming)
    graph = graphs.graph()
    with graphs.capture(graph):
        step()
    return graph.replay


GRAPHED = Runner(as_is, graphed)


@dataclass(frozen=True, slots=True)
class Flash:
    varlen: Callable[..., torch.Tensor]

    def __call__(self, query: torch.Tensor, key: torch.Tensor, value: torch.Tensor, spans: Spans, /) -> torch.Tensor:
        return self.varlen(
            query,
            key,
            value,
            spans.starts_q,
            spans.starts_k,
            1,
            spans.longest,
            scale=spans.scale,
            enable_gqa=True,
            seqused_k=spans.used,
        )


FLASH = Flash(cast("Callable[..., torch.Tensor]", varlen_attn))
