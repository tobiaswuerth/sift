import http.client
import json
from dataclasses import dataclass
from typing import cast, final, override

from sift.api.errors import InternalError, StoreUnavailableError
from sift.api.events import Reporter
from sift.api.wire import encoded
from sift.interfaces.acts.acting import Act
from sift.interfaces.server.endpoint import Endpoint
from sift.remote.lines import MOST_LINE, Voice, answer_of, refusal

LOCALHOST = "127.0.0.1"
QUIET_SECONDS = 120.0
UNFINISHED = "the home process ended its answer unfinished"
UNREADABLE = "the home process answered what this sift cannot read"
LOG_REMEDY = "see its log in SIFT_HOME/logs, and ask again"
SILENT_REMEDY = "see whether sift serve still runs there; else stop it and start it again"
BUSY = "the home process holds as many connections as it takes"
BUSY_REMEDY = "ask again in a moment; else see what opens connections to it and leaves them open"
HOME = Voice(UNFINISHED, UNREADABLE, LOG_REMEDY, "the home process", BUSY, BUSY_REMEDY)


@dataclass(frozen=True, slots=True)
class ClientLimits:
    quiet: float = QUIET_SECONDS
    longest: int = MOST_LINE


NO_LONGER = ClientLimits()


@final
class WholeRequests(http.client.HTTPConnection):
    def __init__(self, port: int, quiet: float) -> None:
        super().__init__(LOCALHOST, port, timeout=quiet)
        self.unsent = bytearray()

    @override
    def send(self, data: object) -> None:
        self.unsent += cast("bytes", data)

    @override
    def getresponse(self) -> http.client.HTTPResponse:
        whole, self.unsent = bytes(self.unsent), bytearray()
        super().send(whole)
        return super().getresponse()


def sent[R, A](endpoint: Endpoint, act: Act[R, A], request: R, report: Reporter, limits: ClientLimits = NO_LONGER) -> A:
    connection = WholeRequests(endpoint.port, limits.quiet)
    headers = {"Authorization": f"Bearer {endpoint.token}", "Content-Type": "application/json"}
    try:
        connection.request("POST", f"/api/{act.name}", json.dumps(encoded(request), allow_nan=False).encode(), headers)
        with connection.getresponse() as response:
            if response.status != http.client.OK:
                raise refusal(response, limits.longest, HOME)
            return answer_of(cast("type[A]", act.answer), response, report, limits.longest, HOME)
    except http.client.IncompleteRead:
        raise InternalError(UNFINISHED, LOG_REMEDY) from None
    except (ConnectionError, TimeoutError) as error:
        said = f"the home process on port {endpoint.port} does not answer: {error}"
        raise StoreUnavailableError(said, SILENT_REMEDY) from None
    except http.client.HTTPException:
        raise InternalError(UNREADABLE, LOG_REMEDY) from None
    finally:
        connection.close()
