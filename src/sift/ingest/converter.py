import asyncio
import builtins
from collections.abc import Callable, Coroutine, Generator, Mapping
from contextlib import closing, contextmanager
from functools import partial
from typing import TYPE_CHECKING

import xberg
from xberg.options import ConversionOptions, SecurityLimits

from sift.domain.text.documents import Conversion, Convert, Converted, Unread

if TYPE_CHECKING:
    from sift.api.fields import FieldValue

MOST_COMPRESSION = 10_000

type Loops = Callable[[], asyncio.AbstractEventLoop]
type Run = Callable[[Coroutine[object, object, xberg.ExtractionResult]], xberg.ExtractionResult]
type Extract = Callable[[bytes, str], xberg.ExtractionResult]


def _failures_named(names: Mapping[str, object]) -> tuple[type[BaseException], ...]:
    return tuple(
        kind
        for kind in names.values()
        if isinstance(kind, type) and issubclass(kind, BaseException) and kind not in {BaseException, Exception}
    )


PYTHONS_OWN = _failures_named(vars(builtins))


def _config() -> xberg.ExtractionConfig:
    return xberg.ExtractionConfig(
        output_format="markdown",
        use_cache=False,
        disable_ocr=True,
        html_options=ConversionOptions(extract_metadata=False),
        security_limits=SecurityLimits(max_compression_ratio=MOST_COMPRESSION),
    )


def extracted(raw: bytes, name: str, run: Run) -> xberg.ExtractionResult:
    return run(xberg.extract(xberg.ExtractInput(kind="bytes", bytes=raw, filename=name), _config()))


def converted(raw: bytes, name: str, extract: Extract) -> Conversion:
    try:
        result = extract(raw, name)
    except RecursionError:
        raise
    except (RuntimeError, xberg.XbergError) as error:
        return Unread(str(error))
    except BaseException as failure:
        if isinstance(failure, PYTHONS_OWN):
            raise
        return Unread(f"the converter failed: {failure}", next_release=True)
    (found,) = result.results
    about = found.metadata
    named: dict[str, FieldValue] = {
        "title": about.title,
        "authors": about.authors,
        "subject": about.subject,
        "keywords": about.keywords,
        "language": about.language,
        "created": about.created_at,
        "modified": about.modified_at,
    }
    return Converted(found.content, {name: value for name, value in named.items() if value})


@contextmanager
def converting(loops: Loops = asyncio.new_event_loop) -> Generator[Convert]:
    with closing(asyncio.Runner(loop_factory=loops)) as runner:
        yield partial(converted, extract=partial(extracted, run=runner.run))
