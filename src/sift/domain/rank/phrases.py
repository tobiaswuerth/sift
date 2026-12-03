from collections.abc import Callable, Mapping, Sequence

from sift import _native
from sift.domain.arrays import Ascending, Ids, integers, whole

type Occurrences = tuple[Ids, Ids, Ids]
type Counting = Callable[[Ids, Sequence[Occurrences], Sequence[int]], bytes]


def merged(places: Ids, counts: Ids) -> tuple[Ids, Ids]:
    found, sums = _native.summed_by_id(whole(places), whole(counts))
    return integers(found), integers(sums)


def phrase_counts(
    candidates: Ascending,
    words: Mapping[str, Occurrences],
    tokens: Sequence[str],
    count: Counting = _native.phrase_counts,
) -> Ids:
    told = [(whole(places), whole(counts), whole(positions)) for places, counts, positions in words.values()]
    at = {word: number for number, word in enumerate(words)}
    return integers(count(whole(candidates.values), told, [at[token] for token in tokens]))
