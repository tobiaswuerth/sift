from dataclasses import replace

from sift.api.collections import Audience
from sift.api.jobs import JobsListed, ListJobs, ServedJob
from sift.app.collections import chosen
from sift.interfaces.acts.acting import Act, Acting, no_job


def seen_by(acting: Acting) -> frozenset[str] | None:
    if acting.audience is Audience.PEOPLE:
        return None
    return frozenset(one.name for one in chosen(acting.settings.home, (), acting.audience))


def _kept(job: ServedJob, seen: frozenset[str] | None) -> bool:
    return seen is not None and job.collection is not None and job.collection not in seen


def shown_job(job: ServedJob, seen: frozenset[str] | None) -> ServedJob:
    return replace(job, collection=None, done=None) if _kept(job, seen) else job


def _stopped(acting: Acting, number: int, seen: frozenset[str] | None) -> int:
    if any(job.id == number and _kept(job, seen) for job in acting.jobs.listed()):
        raise no_job(number)
    return acting.jobs.stopped(number).id


def _jobs(acting: Acting, request: ListJobs) -> JobsListed:
    seen = seen_by(acting)
    stopped = None if request.stop is None else _stopped(acting, request.stop, seen)
    return JobsListed(tuple(shown_job(job, seen) for job in acting.jobs.listed()), stopped)


JOBS = Act("jobs", ListJobs, JobsListed, _jobs)
