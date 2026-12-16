from sift.storage.database import Count, Reading, Value, Writing, first, rows, run

MODEL_KEY, WIDTH_KEY, RECIPE_KEY = "vector_model", "vector_width", "vector_recipe"
READ_AS_TEXT_KEY = "vectors_read_as_text"
HELD_META = "SELECT value FROM meta WHERE key = ? AND (SELECT vectors FROM counts) > 0"


def _meta(transaction: Reading, key: str) -> str | None:
    found = first(transaction, Value, HELD_META, (key,))
    return None if found is None else found.value


def model_of(transaction: Reading) -> str | None:
    return _meta(transaction, MODEL_KEY)


def recipe_of(transaction: Reading) -> str | None:
    return _meta(transaction, RECIPE_KEY)


def width_held(transaction: Reading) -> int | None:
    found = _meta(transaction, WIDTH_KEY)
    return None if found is None else int(found)


def left(transaction: Reading) -> int:
    (found,) = rows(transaction, Count, "SELECT chunks - vectors FROM counts")
    return found.n


def read_as_text(transaction: Reading) -> bool:
    return first(transaction, Value, "SELECT value FROM meta WHERE key = ?", (READ_AS_TEXT_KEY,)) is not None


def mark_read_as_text(transaction: Writing) -> None:
    run(transaction, "INSERT OR REPLACE INTO meta(key, value) VALUES (?, '1')", (READ_AS_TEXT_KEY,))


def vectors_held(transaction: Reading) -> int:
    (found,) = rows(transaction, Count, "SELECT vectors FROM counts")
    return found.n
