import dataclasses
import json
import shutil
import sys
from pathlib import Path
from typing import cast

from sift.interfaces.server.endpoint import found, own_endpoint, written
from sift.interfaces.server.keys import sharing_key
from tests.former_homes import former_home, hashed
from tests.mails import WORD, mail_bytes, message, sample
from tests.serving import older_refused, older_shown, replaced_noted
from tests.surface import process
from tests.surface.smoke import Answer, Done, Smoke, answer, answering, finding, ids, indexed, listed, ok
from tests.surface.stdio import STDIO, answers_of, found_ids, stdio_search
from tests.workers import nobody_listens


def similar_run(smoke: Smoke) -> None:
    smoke.checked(
        "similar",
        "notes/rl.md",
        "--json",
        "--compact",
        holds=lambda done: ok(done) and sorted(ids(done)) == ["notes/huge.txt", "notes/sub/brush.md"],
    )


def models_run(smoke: Smoke, notes: Path) -> None:
    indexed(smoke, notes)
    smoke.checked(
        "embed",
        holds=lambda done: (
            (done.returncode, done.stdout) == (0, "")
            and "  embed          3 passages" in done.stderr
            and "  load           1 model " in done.stderr
            and ("%|" in done.stderr, "it/s]" in done.stderr) == (False, False)
        ),
    )
    smoke.checked(
        "vsearch",
        "learning",
        "-k",
        "1",
        "--json",
        holds=lambda done: len(ids(done)) == 1 and "  load           1 model " in done.stderr,
    )
    similar_run(smoke)
    (notes.parent / "cases.json").write_text(
        json.dumps([{"query": "reward shaping", "relevant": ["notes/rl.md"]}]), encoding="utf-8"
    )
    smoke.checked(
        "bench",
        "cases.json",
        "--collection",
        "notes",
        "--json",
        cwd=notes.parent,
        holds=lambda done: (done.returncode, answer(done)["cases"]) == (0, 1),
    )
    smoke.checked("vsearch", "learning", "--path", "sub/*", "--json", holds=finding("notes/sub/brush.md"))
    smoke.checked(
        "query",
        "reward shaping",
        "-k",
        "1",
        holds=lambda done: (
            (done.returncode, done.stdout.split("\n")[1].strip().startswith("notes/")) == (0, True)
            and done.stderr.startswith("  load           2 models ")
            and done.stderr.splitlines()[-1].startswith(
                "1 result, more follow  \N{MIDDLE DOT}  hybrid  \N{MIDDLE DOT}  1 collection"
            )
        ),
    )


def lent_run(smoke: Smoke, worker: Smoke, notes: Path) -> None:
    with process.lending(worker.home, worker.model, worker.reranker) as lent:
        smoke.remote = lent.remote
        indexed(smoke, notes)
        smoke.checked(
            "embed",
            holds=lambda done: (done.returncode, "  embed          3 passages" in done.stderr) == (0, True),
        )
        smoke.checked("query", "reward shaping", "-k", "1", "--json", holds=finding("notes/rl.md"))
    stopped = cast("object", json.loads(lent.answered[0]))
    port = lent.remote.rsplit(":", 1)[1]
    assert (lent.running.returncode, stopped) == (0, {"url": f"https://{process.LOOPBACK}:{port}"}), lent.said
    worker.exercised.append(process.WORKER)
    (log,) = (worker.home / "logs").glob("worker-*.log")
    assert lent.remote.split("@")[0] not in log.read_text(encoding="utf-8")


def imported_run(smoke: Smoke, notes: Path) -> None:
    former = former_home(smoke.home.parent / "former-made", {"notes": notes}, hashed())
    smoke.checked(
        "import",
        "--home",
        str(former),
        "--collection",
        "notes",
        "--json",
        holds=lambda done: (done.returncode, [each["name"] for each in listed(done, "collections")]) == (0, ["notes"]),
    )
    smoke.checked("status", "--json", holds=lambda done: '"name": "notes"' in done.stdout)


def records_run(smoke: Smoke, notes: Path) -> None:
    home = smoke.home
    indexed(smoke, notes)
    papers = notes / "papers"
    papers.mkdir()
    (papers / "p.jsonl").write_bytes(b'{"key": "p1", "headline": "Brush strokes", "body": "learning to paint"}\n')
    chosen = ("--id-field", "key", "--title-field", "headline", "--text-fields", "body", "--title-from", "heading")
    store = ("--store", str(home / "kept" / "papers.sqlite"), "--nested", "--follow-links")
    smoke.checked(
        "add",
        str(papers),
        "--name",
        "papers",
        *store,
        *chosen,
        "--json",
        holds=lambda done: (done.returncode, answer(done)["name"]) == (0, "papers"),
    )
    smoke.checked("index", "papers", "--json", holds=lambda done: done.returncode == 0)
    smoke.checked(
        "get",
        "papers/p.jsonl#p1",
        "--json",
        holds=lambda done: (
            [(record["title"], record["text"]) for record in listed(done, "found")]
            == [("Brush strokes", "# Brush strokes\n\nlearning to paint")]
        ),
    )
    smoke.checked(
        "embed",
        "papers",
        "--reset",
        "--json",
        holds=lambda done: (done.returncode, cast("Answer", answer(done)["error"])["field"]) == (2, "reset"),
    )
    smoke.checked("embed", "--reset", "--json", holds=lambda done: done.returncode == 0)


def documents_run(smoke: Smoke, folder: Path) -> None:
    folder.mkdir()
    shutil.copy(sample(".pdf"), folder / "pigments.pdf")
    attached = [("contract.docx", sample(".docx").read_bytes(), WORD)]
    (folder / "offer.eml").write_bytes(mail_bytes(message(headers={"Subject": "Offer"}, attachments=attached)))
    (folder / "broken.pdf").write_bytes(b"%PDF-1.4 the rest is missing")
    smoke.checked("add", str(folder), "--name", "docs", holds=lambda done: done.returncode == 0)
    smoke.checked("index", holds=lambda done: (done.returncode, "  done  +3  ~0  -0  " in done.stderr) == (0, True))
    smoke.checked(
        "search",
        "Kubelka-Munk",
        "--json",
        holds=lambda done: sorted(ids(done)) == ["docs/offer.eml#contract.docx", "docs/pigments.pdf"],
    )
    smoke.checked(
        "get", "docs/offer.eml#contract.docx", holds=lambda done: done.stdout.startswith("# Kubelka-Munk theory\n")
    )
    smoke.checked("status", "docs", "--unreadable", "--json", holds=lambda done: '"path": "broken.pdf"' in done.stdout)


def said(done: Done) -> tuple[int, str, str]:
    return done.returncode, done.stdout, done.stderr


def _names(each: Answer) -> list[object]:
    return [one["name"] for one in cast("list[Answer]", each["collections"])]


def connected_run(smoke: Smoke, port: int) -> None:
    elsewhere, address = (
        Smoke(smoke.home.parent / "elsewhere"),
        f"https://{sharing_key(smoke.home).key}@127.0.0.1:{port}",
    )
    elsewhere.checked("connect", "served", address, "--json", holds=lambda done: _names(answer(done)) == ["notes"])
    elsewhere.checked(
        "status", "--json", holds=lambda done: [_names(each) for each in listed(done, "machines")] == [["notes"]]
    )
    elsewhere.checked("search", "stroke", "--json", "--compact", holds=finding("served:notes/huge.txt"))
    elsewhere.checked("get", "served:notes/sub/brush.md", holds=lambda done: done.stdout == "# Brush\n")
    elsewhere.checked("deactivate", "served:notes", "--json", holds=answering("changed", ["served:notes"]))
    elsewhere.checked("search", "stroke", "--json", "--compact", holds=finding())
    elsewhere.checked("activate", "served:notes", "--json", holds=answering("changed", ["served:notes"]))
    elsewhere.checked("disconnect", "served", "--json", holds=lambda done: answer(done) == {"name": "served"})
    smoke.exercised.extend(elsewhere.exercised)


def served_run(smoke: Smoke, notes: Path, more: Path) -> None:
    home = smoke.home
    indexed(smoke, notes)
    asked = (("search", "brush", "--json"), ("status", "--json"), ("get", "notes/none.md"))
    assert smoke.ran("share", "notes").returncode == 0
    alone = [said(smoke.ran(*argv)) for argv in asked]
    port = nobody_listens()
    with process.served(home, argv=process.sharing_on(port)) as running:
        assert [said(smoke.ran(*argv)) for argv in asked] == alone
        smoke.exercised.append(process.sharing_on(port))
        connected_run(smoke, port)
        again = smoke.ran("index")
        assert (again.returncode, "  done  +0  ~0  -0  " in again.stderr) == (0, True)
        smoke.checked(
            "jobs", "--json", holds=lambda done: (done.returncode, answer(done)) == (0, {"jobs": [], "stopped": None})
        )
        smoke.checked(
            "top",
            "--json",
            holds=lambda done: (done.returncode, cast("int", answer(done)["answered"]) >= 2) == (0, True),
        )
        smoke.checked(
            "jobs",
            "--stop",
            "99",
            holds=lambda done: (done.returncode, "there is no job 99" in done.stderr) == (1, True),
        )
        smoke.checked(
            "add",
            more.name,
            "--json",
            cwd=more.parent,
            holds=lambda done: (
                (done.returncode, answer(done)["name"], answer(done)["folder"]) == (0, "more", str(more))
            ),
        )
        smoke.checked("rm", "more", "--json", holds=lambda done: (done.returncode, answer(done)["documents"]) == (0, 0))
        smoke.checked(
            "ui",
            "--no-browser",
            "--json",
            holds=lambda done: (
                (done.returncode, answer(done)["served"], str(answer(done)["url"]).endswith("/ui")) == (0, False, True)
            ),
        )
    assert (running.poll() is not None, found(process.settings_of(home))) == (True, None)
    (log,) = (home / "logs").glob("serve-*.log")
    logged = log.read_text(encoding="utf-8")
    answered = ("search", "status", "get", "index", "add", "rm")
    assert [name for name in answered if f" INFO sift.server: {name} answered " not in logged] == []
    through = process.through_stdio(home, STDIO, stdio_search("stroke"))
    assert (through.returncode, found_ids(answers_of(through.stdout)[2])) == (0, ["notes/huge.txt"]), through
    smoke.exercised.append(STDIO)


def older_home_run(smoke: Smoke, notes: Path) -> None:
    home = smoke.home
    indexed(smoke, notes)
    settings, sent = process.settings_of(home), stdio_search("stroke")
    with process.served(home):
        running = found(settings)
        assert running is not None
        older = dataclasses.replace(running, contract=(2, 0))
        written(own_endpoint(settings), older)
        shown = older_shown(older, "2.0", sys.platform)
        for argv in (("status",), ("ui", "--no-browser"), ("serve", "--port", "0")):
            smoke.checked(*argv, holds=lambda done: (done.returncode, done.stdout, done.stderr) == (1, "", shown))
        refused = answers_of(process.stdio_ran(home, STDIO, sent).stdout)
        written(own_endpoint(settings), running)
    said, fix = older_refused(older, "2.0", sys.platform)
    errors = [cast("Answer", answer.get("error"))["message"] for answer in refused.values()]
    assert errors == [f"{said}; fix: {fix}"] * 2
    through = process.through_stdio(home, STDIO, sent)
    assert (through.returncode, found_ids(answers_of(through.stdout)[2])) == (0, ["notes/huge.txt"]), through


def replaced_home_run(smoke: Smoke, notes: Path) -> None:
    home = smoke.home
    indexed(smoke, notes)
    installed = home.parent / "installed"
    record = installed / "sift_rag-9.9.9.dist-info"
    record.mkdir(parents=True)
    (record / "METADATA").write_text("Metadata-Version: 2.1\nName: sift-rag\nVersion: 9.9.9\n", encoding="utf-8")
    (record / "RECORD").write_text(f"{record.name}/METADATA,,\n{record.name}/RECORD,,\n", encoding="utf-8")
    with process.served(home, first_on_path=installed):
        running = found(process.settings_of(home))
        assert running is not None
        assert running.version == "9.9.9"
        smoke.checked("status", "--json", holds=ok)
        shutil.rmtree(record)
        said, fix = replaced_noted(running, sys.platform)
        noted = f" note  {said}\n  fix  {fix}\n"
        smoke.checked("status", "--json", holds=lambda done: (done.returncode, done.stderr) == (0, noted))
