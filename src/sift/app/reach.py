from sift.api.errors import Problem
from sift.api.indexing import Skipped

OUT_OF_REACH_REMEDY = "see that its folder and its store can be read, then run it again"


def out_of_reach(error: OSError) -> Skipped:
    return Skipped(Problem.OS, f"it is out of reach ({error.strerror or error})", OUT_OF_REACH_REMEDY)
