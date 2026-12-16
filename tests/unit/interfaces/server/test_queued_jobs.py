import http.client
import json
import threading
from concurrent.futures import ThreadPoolExecutor
from typing import cast

import pytest

from sift.api.collections import Audience
from sift.api.errors import JobStoppedError
from sift.api.serving import Served
from sift.interfaces.acts.acting import Acting
from sift.interfaces.server.app import Sent, run_job
from sift.interfaces.server.handled import HANDLED, Handled
from sift.interfaces.server.jobs import STOPPED, Jobs
from sift.settings import Settings
from tests.serving import Line, asked, running, streaming
from tests.unit.interfaces.server.test_jobs import jobs_of, listed
from tests.waits import joined, waited


def held_write(started: threading.Event, release: threading.Event, ran: list[str]) -> Handled:
    def writing(_acting: Acting, _data: object) -> object:
        ran.append("ran")
        started.set()
        waited(release, 30)
        return Served("written")

    return Handled(writing, writes=True)


def stopped_errors(rest: bytes) -> list[Line]:
    errors = [cast("Line", json.loads(line))["error"] for line in rest.splitlines() if line.startswith(b'{"error"')]
    return [cast("Line", error) for error in errors]


def read_in_background(response: http.client.HTTPResponse, into: list[bytes]) -> threading.Thread:
    reader = threading.Thread(target=lambda: into.append(response.read()), daemon=True)
    reader.start()
    return reader


def test_a_job_stopped_while_it_waits_is_told_at_once_though_the_job_ahead_still_runs(settings: Settings) -> None:
    started, release, ran, rest = threading.Event(), threading.Event(), list[str](), list[bytes]()
    with running(settings, {**HANDLED, "add": held_write(started, release, ran)}) as server:
        first = threading.Thread(target=asked, args=(server, "add", {}), daemon=True)
        first.start()
        assert started.wait(30)
        with streaming(server, "add") as response:
            _ = response.readline()
            reader = read_in_background(response, rest)
            assert jobs_of(server, {"stop": 2})["stopped"] == 2
            joined(reader, 10)
            leaving = [job["id"] for job in listed(server)]
            release.set()
        joined(first, 30)
    (error,) = stopped_errors(rest[0])
    assert (error["kind"], error["message"], rest[0].endswith(b"}\n"), ran, leaving) == (
        "stopped",
        STOPPED,
        True,
        ["ran"],
        [1],
    )


def test_ctrl_c_ends_the_jobs_that_wait_at_once_and_stops_the_one_that_runs(settings: Settings) -> None:
    started, release, ran, rest = threading.Event(), threading.Event(), list[str](), list[bytes]()
    with running(settings, {**HANDLED, "add": held_write(started, release, ran)}) as server:
        first = threading.Thread(target=asked, args=(server, "add", {}), daemon=True)
        first.start()
        assert started.wait(30)
        with streaming(server, "add") as response:
            _ = response.readline()
            reader = read_in_background(response, rest)
            stopped = [job.number for job in server.serving.jobs.stop_all()]
            joined(reader, 10)
            release.set()
        joined(first, 30)
    assert (stopped, [error["kind"] for error in stopped_errors(rest[0])], ran) == ([1, 2], ["stopped"], ["ran"])


def test_a_job_stopped_in_the_moment_before_it_begins_ends_at_its_first_check_without_running(
    settings: Settings,
) -> None:
    ran = list[str]()
    handled = held_write(threading.Event(), threading.Event(), ran)
    with running(settings) as server:
        job = server.serving.jobs.queued("add")
        _ = server.serving.jobs.stopped(job.number)
        with pytest.raises(JobStoppedError, match=STOPPED):
            run_job(server.serving, Sent("add", handled, {}, Audience.PEOPLE), job)
        assert (ran, job.running, server.serving.jobs.listed()) == ([], False, ())


def test_a_job_stopped_before_it_was_handed_to_the_writer_never_runs() -> None:
    jobs, ran, release = Jobs(), list[str](), threading.Event()
    with ThreadPoolExecutor(1) as writer:
        blocker = writer.submit(release.wait, 30)
        job = jobs.queued("add")
        _ = jobs.stopped(job.number)
        later = jobs.submitted(writer, job, lambda: ran.append("ran"))
        release.set()
        _ = blocker.result(30)
    assert (later.cancelled(), ran, jobs.listed()) == (True, [], ())


def test_a_job_that_is_running_when_it_is_stopped_ends_at_its_next_step_not_by_cancellation() -> None:
    jobs, release = Jobs(), threading.Event()
    with ThreadPoolExecutor(1) as writer:
        job = jobs.queued("add")
        began = threading.Event()

        def running_now() -> str:
            began.set()
            waited(release, 30)
            return "ran"

        future = jobs.submitted(writer, job, running_now)
        assert began.wait(30)
        _ = jobs.stopped(job.number)
        release.set()
        assert (future.result(30), future.cancelled(), job.stop.is_set()) == ("ran", False, True)


def test_a_job_is_listed_with_the_seconds_it_has_been_held() -> None:
    jobs = Jobs(clock=iter([10.0, 25.5]).__next__)
    job = jobs.queued("add")
    (listed_job,) = jobs.listed()
    assert (listed_job.id, listed_job.seconds) == (job.number, 15.5)
