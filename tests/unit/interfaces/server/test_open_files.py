import subprocess
import sys
from dataclasses import dataclass, field

import pytest
from hypothesis import given
from hypothesis import strategies as st

from sift.interfaces.server.open_files import MOST_OPEN_FILES, OpenFiles, raise_open_files, raised, system_limits

UNLIMITED = -1
RAISED_IN_A_PROCESS = """
import resource
from sift.interfaces.server.open_files import raise_open_files, system_limits
hard = resource.getrlimit(resource.RLIMIT_NOFILE)[1]
resource.setrlimit(resource.RLIMIT_NOFILE, (256 if hard == resource.RLIM_INFINITY else min(256, hard), hard))
raise_open_files(system_limits())
print(resource.getrlimit(resource.RLIMIT_NOFILE)[0], hard)
"""


@dataclass
class Limits:
    found: tuple[int, int]
    RLIMIT_NOFILE: int = 7
    RLIM_INFINITY: int = UNLIMITED
    made: list[tuple[int, tuple[int, int]]] = field(default_factory=list[tuple[int, tuple[int, int]]])

    def getrlimit(self, resource: int, /) -> tuple[int, int]:
        assert resource == self.RLIMIT_NOFILE
        return self.found

    def setrlimit(self, resource: int, limits: tuple[int, int], /) -> None:
        self.made.append((resource, limits))


@pytest.mark.parametrize(
    "soft, hard, wanted",
    [
        (256, UNLIMITED, MOST_OPEN_FILES),
        (1024, 524_288, MOST_OPEN_FILES),
        (1024, 4096, 4096),
        (65_536, 1_048_576, 65_536),
        (4096, 4096, 4096),
        (UNLIMITED, UNLIMITED, UNLIMITED),
    ],
)
def test_a_soft_limit_of_open_files_below_10_240_is_raised_as_far_as_the_hard_limit_lets_it(
    soft: int, hard: int, wanted: int
) -> None:
    assert raised(OpenFiles(soft, hard), MOST_OPEN_FILES, UNLIMITED) == OpenFiles(wanted, hard)
    assert MOST_OPEN_FILES == 10_240


@given(st.integers(0, 1 << 20), st.integers(0, 1 << 20), st.integers(1, 1 << 16))
def test_raising_never_lowers_the_soft_limit_nor_passes_the_hard_one(soft: int, more: int, wanted: int) -> None:
    hard = soft + more
    made = raised(OpenFiles(soft, hard), wanted, UNLIMITED)
    assert made.hard == hard
    assert made.soft == max(soft, min(wanted, hard))


def test_the_limit_is_set_only_when_it_is_raised() -> None:
    low, high = Limits((256, UNLIMITED)), Limits((65_536, UNLIMITED))
    raise_open_files(low)
    raise_open_files(high)
    raise_open_files(None)
    assert (low.made, high.made) == ([(7, (MOST_OPEN_FILES, UNLIMITED))], [])


def test_windows_alone_sets_no_limit_of_open_files_per_process() -> None:
    assert (system_limits() is None) == (sys.platform == "win32")


@pytest.mark.skipif(sys.platform == "win32", reason="Windows sets no limit of open files per process")
def test_a_process_raises_its_own_soft_limit_of_open_files() -> None:
    run = subprocess.run([sys.executable, "-c", RAISED_IN_A_PROCESS], capture_output=True, text=True, check=True)
    soft, hard = (int(each) for each in run.stdout.split())
    assert soft == min(MOST_OPEN_FILES, hard if hard >= 0 else MOST_OPEN_FILES)
