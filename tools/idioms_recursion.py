import ast
from collections.abc import Callable, Iterator, Mapping
from functools import cache
from types import MappingProxyType

from tools.canonical import canonical
from tools.findings import ROOT, Finding

FIRST_PARTY = "src"
RECURSION_CAUGHT = (
    "RecursionError caught, by name or as a RuntimeError, Exception or BaseException: the interpreter's depth limit "
    "decides, and the work done before it is lost; bound the depth yourself before descending, and let RecursionError "
    "through: re-raise what is caught, or put `except RecursionError: raise` first"
)
RECURSION_AND_BASES = frozenset({"RecursionError", "RuntimeError", "Exception", "BaseException"})


type Tuples = Mapping[str, list[ast.expr]]
type TuplesOf = Callable[[str], Tuples]


def _named_tuples(tree: ast.Module) -> dict[str, list[ast.expr]]:
    found: dict[str, list[ast.expr]] = {}
    for node in tree.body:
        if isinstance(node, ast.Assign) and isinstance(node.value, ast.Tuple):
            names = [target.id for target in node.targets if isinstance(target, ast.Name)]
            found.update(dict.fromkeys(names, node.value.elts))
        elif (
            isinstance(node, ast.AnnAssign) and isinstance(node.value, ast.Tuple) and isinstance(node.target, ast.Name)
        ):
            found[node.target.id] = node.value.elts
    return found


def module_tuples(tree: ast.Module) -> Tuples:
    return MappingProxyType(_named_tuples(canonical(tree)))


@cache
def first_party_tuples(module: str) -> Tuples:
    path = ROOT.joinpath(FIRST_PARTY, *module.split(".")).with_suffix(".py")
    return module_tuples(ast.parse(path.read_text(encoding="utf-8"))) if path.is_file() else MappingProxyType({})


def _caught(node: ast.expr, named: Tuples, tuples_of: TuplesOf, seen: frozenset[str]) -> Iterator[str]:
    if isinstance(node, ast.Tuple):
        for each in node.elts:
            yield from _caught(each, named, tuples_of, seen)
        return
    dotted = ast.unparse(node)
    module, _, name = dotted.rpartition(".")
    held = tuples_of(module) if module else named
    if name not in held:
        yield name
        return
    for each in () if dotted in seen else held[name]:
        yield from _caught(each, held, tuples_of, seen | {dotted})


def _raises_again(handler: ast.ExceptHandler) -> bool:
    return any(isinstance(node, ast.Raise) and node.exc is None for node in handler.body)


def _caught_by(handler: ast.ExceptHandler, named: Tuples, tuples_of: TuplesOf) -> frozenset[str]:
    if handler.type is None:
        return frozenset({"BaseException"})
    return frozenset(_caught(handler.type, named, tuples_of, frozenset()))


def recursion_caught(path: str, tree: ast.Module, tuples_of: TuplesOf = first_party_tuples) -> Iterator[Finding]:
    named = _named_tuples(tree)
    for node in ast.walk(tree):
        if not isinstance(node, ast.Try | ast.TryStar):
            continue
        let_through = False
        for handler in node.handlers:
            caught, again = _caught_by(handler, named, tuples_of), _raises_again(handler)
            if caught & RECURSION_AND_BASES and not (let_through or again):
                yield Finding(path, handler.lineno, RECURSION_CAUGHT)
            let_through = let_through or ("RecursionError" in caught and again)
