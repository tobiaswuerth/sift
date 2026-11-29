from pathlib import Path

from tests.homes import home_of
from tests.models import Hashed

LONG = "\n\n".join(["Pruning skips ranges that cannot win. " * 20] * 8)

NOTES = {
    "notes/pruning.md": f"# Block-Max Pruning\n\nRanges are scored best bound first.\n\n## More\n\n{LONG}\n",
    "notes/halo.md": "---\nauthor: Ada Quill\ndoi: 10.1000/halo\n---\n# Halo\n\nDark matter halo models.\n",
    "notes/matter.md": (
        "---\ntags: [cosmology, physics]\nseen: {by: nobody}\n---\n# Matter\n\nDark matter, and matter again.\n"
    ),
    **{f"notes/filler{n}.md": f"# Filler {n}\n\nNothing to see here, note {n}.\n" for n in range(6)},
}

COPIES = {
    f"{name}/w{n}.md": f"---\ndoi: 10.1000/w{n}\n---\n# Work {n}\n\n{'quasar ' * (4 - n)}light.\n"
    for name in ("a", "b", "c")
    for n in range(4)
}


def noted(tmp_path: Path, *, embedded: bool = True) -> Path:
    return home_of(tmp_path, NOTES, embedded=Hashed() if embedded else None)
