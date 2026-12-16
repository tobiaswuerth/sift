import argparse
import contextlib
import sys
import time
from collections.abc import Callable, Sequence
from dataclasses import dataclass
from datetime import datetime
from functools import partial
from pathlib import Path
from typing import TYPE_CHECKING, BinaryIO, Protocol, TextIO, cast, override

from sift.api.errors import InternalError, InvalidRequestError, SiftError
from sift.api.package import PACKAGE
from sift.domain.text.decoding import encodable
from sift.interfaces.cli.arguments import flags, options
from sift.interfaces.cli.context import Context
from sift.interfaces.cli.entries import ENTRIES, EXAMPLES, command_of, log_of
from sift.interfaces.cli.flags import file_or_id
from sift.interfaces.cli.heavy import endpoints, logs, windows
from sift.interfaces.cli.notice import former_home, notice
from sift.interfaces.cli.shown.outcome import (
    DONE,
    FAILED,
    INTERRUPTED,
    UNFORESEEN_REMEDY,
    USAGE,
    Shown,
    failure,
    stopped_writing,
    unforeseen,
)
from sift.interfaces.cli.usage import Parser, asked_json, parsed
from sift.interfaces.console.live import Live, ticking
from sift.interfaces.console.progress import Looks
from sift.interfaces.console.streams import (
    ReaderLeftError,
    columns,
    descriptor,
    is_terminal,
    let_go,
    say,
    utf8,
    write_results,
)
from sift.interfaces.console.style import PLAIN, Asked, Colour, Style, Terminal, style_of
from sift.interfaces.console.text import printable_text
from sift.late import late
from sift.settings import VARIABLES, Settings, from_environment, user_folder, whole_path

if TYPE_CHECKING:
    from sift.interfaces.cli.logs import Log
    from sift.interfaces.cli.updates import Checking
    from sift.interfaces.server.endpoint import Endpoint

DESCRIPTION = "Fast local search over your documents and notes."
METADATA = "importlib.metadata"
SETTINGS_HEADING = "settings, read from the environment:"
EXIT_CODES = f"  {DONE} done, {FAILED} failed, {USAGE} refused as asked, {INTERRUPTED} stopped"
NO_TEXT_REMEDY = "name files and folders in UTF-8, or rename this one"
NO_COMMAND_GIVEN = "no command given"
NO_COMMAND_REMEDY = "name one, e.g. sift status --json; see sift --help"
STOPPED_WATCHING = "stopped watching: the home process goes on with it; sift jobs lists it and stops it"
BROWSER = "webbrowser"
JSON_HELP = "answer in JSON"
COLOR_HELP = "colour what sift says (default: auto)"
VERSION_HELP = "say which sift this is"


class Metadata(Protocol):
    def version(self, distribution_name: str) -> str: ...


class VersionAction(argparse.Action):
    def __init__(self, option_strings: Sequence[str], dest: str) -> None:
        super().__init__(option_strings, dest, nargs=0, default=argparse.SUPPRESS, help=VERSION_HELP)

    @override
    def __call__(
        self,
        parser: argparse.ArgumentParser,
        namespace: argparse.Namespace,
        values: str | Sequence[object] | None,
        option_string: str | None = None,
    ) -> None:
        write_results(sys.stdout, (f"sift {_version()}",))
        parser.exit()


def _version() -> str:
    return late(METADATA, Metadata).version(PACKAGE)


class StoppedError(Exception):
    said: tuple[str, ...]

    def __init__(self, said: tuple[str, ...]) -> None:
        super().__init__(said)
        self.said = said


@dataclass(frozen=True, slots=True)
class SettingsSource:
    read: Callable[[], Settings]
    user: Path | None
    cwd: Path


def _read(written: str, empty: str, read: Callable[[str], object]) -> str:
    if not written.strip():
        raise argparse.ArgumentTypeError(empty)
    try:
        return str(read(written))
    except InvalidRequestError as error:
        raise argparse.ArgumentTypeError(f"{error.message}: {error.remedy}") from None


def _placed(user: Path | None, cwd: Path, written: str) -> str:
    return _read(written, "an empty path names nothing", lambda text: whole_path(text, user, cwd))


def _epilog() -> str:
    width = max(map(len, VARIABLES)) + 2
    settings = (f"  {name:<{width}}{said}" for name, said in VARIABLES.items())
    examples = (f"  {example}" for example in EXAMPLES)
    return "\n".join(["examples:", *examples, "", "exit codes:", EXIT_CODES, "", SETTINGS_HEADING, *settings])


def _file_or_id(user: Path | None, cwd: Path, written: str) -> str:
    return _read(written, "an empty id names nothing", lambda text: file_or_id(user, cwd, text))


def parser(user: Path | None, cwd: Path) -> argparse.ArgumentParser:
    built = Parser(
        prog="sift",
        description=DESCRIPTION,
        epilog=_epilog(),
        formatter_class=argparse.RawDescriptionHelpFormatter,
        allow_abbrev=False,
    )
    built.color = False
    built.add_argument("--version", action=VersionAction)
    built.add_argument("--json", action="store_true", help=JSON_HELP)
    built.add_argument("--color", choices=list(Colour), default=Colour.AUTO, help=COLOR_HELP)
    commands = built.add_subparsers(dest="command", metavar="COMMAND")
    for name, each in ENTRIES.items():
        chosen = commands.add_parser(
            name, help=each.help, description=each.help, epilog=f"e.g. {each.example}", allow_abbrev=False
        )
        chosen.color = False
        options(chosen, each.request, partial(_placed, user, cwd), partial(_file_or_id, user, cwd))
        chosen.add_argument("--json", action="store_true", default=argparse.SUPPRESS, help=JSON_HELP)
        chosen.add_argument("--color", choices=list(Colour), default=argparse.SUPPRESS, help=COLOR_HELP)
    return built


def _style(err: TextIO | None, settings: Settings, choice: Colour) -> Style:
    terminal = is_terminal(err)
    target = None if err is None else descriptor(err)
    escapes = terminal and target is not None and _escapes_work(target)
    return style_of(Terminal(terminal, escapes), Asked(choice, settings.no_color, settings.dumb))


def _live(err: TextIO | None, settings: Settings, style: Style, platform: str, clock: Callable[[], float]) -> Live:
    redraw = is_terminal(err) and not settings.dumb
    width = partial(columns, err) if err is not None else lambda: 0
    target = None if err is None else descriptor(err)
    escapes = redraw and target is not None and _escapes_work(target)
    looks = Looks(style, platform, shows_secrets=True)
    return Live(err, looks, redraw=redraw, columns=width, clock=clock, escapes=escapes)


def _local_now() -> datetime:
    return datetime.now().astimezone()


class Browser(Protocol):
    def open_new_tab(self, url: str) -> bool: ...


def in_browser(url: str, module: str = BROWSER) -> None:
    _ = late(module, Browser).open_new_tab(url)


def _standard_stdio() -> tuple[BinaryIO, BinaryIO]:
    return sys.stdin.buffer, sys.stdout.buffer


@dataclass(frozen=True, slots=True)
class Host:
    platform: str = sys.platform
    browse: Callable[[str], None] = in_browser
    clock: Callable[[], float] = time.perf_counter
    now: Callable[[], datetime] = _local_now
    checking: "Checking | None" = None
    version: Callable[[], str] = _version
    stdio: Callable[[], tuple[BinaryIO, BinaryIO]] = _standard_stdio


HOST = Host()


@dataclass(frozen=True, slots=True)
class _Chosen:
    command: str
    namespace: argparse.Namespace
    json: bool
    style: Style


def _escapes_work(descriptor: int) -> bool:
    console = windows()
    return console.escapes_work(console.console(), descriptor)


def _server(settings: Settings, command: str, host: Host) -> "Endpoint | None":
    if ENTRIES[command].here:
        return None
    return endpoints().readable(settings, host.version, host.platform)


def _commanded(chosen: _Chosen, settings: Settings, host: Host, live: Live, log: "Log | None") -> Shown:
    told = live if log is None else logs().heard_too(live, log, host.clock)
    server: Endpoint | None = None
    command = command_of(chosen.command)
    try:
        server = _server(settings, chosen.command, host)
        for noted in () if server is None else endpoints().unshared(server, settings):
            told(noted)
        context = Context(
            settings,
            host.platform,
            chosen.json,
            chosen.style,
            told,
            host.browse,
            host.version,
            host.stdio,
            host.clock,
            server,
            drawn_in_place=live.redraw and live.escapes,
        )
        with ticking(told.tick):
            return command.run(chosen.namespace, context)
    except (SiftError, OSError) as error:
        return failure(error, chosen.style, as_json=chosen.json, flags=flags(ENTRIES[chosen.command].request))
    except KeyboardInterrupt:
        if log is not None:
            log.stopped()
        if command.writes:
            kept = stopped_writing(live.view, host.platform, chosen.style)
            raise StoppedError(kept if server is None else (STOPPED_WATCHING,)) from None
        raise
    except Exception:
        if log is not None:
            log.failed()
        raise
    finally:
        live.close()


def _heading(command: str) -> str:
    return f"sift {_version()}, {command}"


def _logged(asked: _Chosen, settings: Settings, host: Host, live: Live) -> Shown:
    named = log_of(asked.command, cast("dict[str, object]", vars(asked.namespace)))
    if named is None:
        return _commanded(asked, settings, host, live, None)
    with contextlib.ExitStack() as held:
        try:
            log = held.enter_context(logs().logged(settings.home, named, host.now(), _heading(asked.command)))
        except OSError as error:
            live.close()
            return failure(error, asked.style, as_json=asked.json)
        found = _commanded(asked, settings, host, live, log)
        say(log, found.messages)
        log.ended(found.code)
        return found


def _no_command(built: argparse.ArgumentParser, *, as_json: bool) -> Shown:
    if as_json:
        return failure(InvalidRequestError(NO_COMMAND_GIVEN, NO_COMMAND_REMEDY), PLAIN, as_json=True)
    return Shown((built.format_help().rstrip("\n"),), ())


def _ran(
    argv: Sequence[str],
    source: SettingsSource,
    streams: tuple[TextIO | None, TextIO | None],
    host: Host,
) -> Shown | int:
    out, err = streams
    platform = host.platform
    if (odd := next((argument for argument in argv if not encodable(argument)), None)) is not None:
        refused = InvalidRequestError(f"an argument is no text: {odd!r}", NO_TEXT_REMEDY)
        return failure(refused, PLAIN, as_json=asked_json([each for each in argv if encodable(each)]))
    built = parser(source.user, source.cwd)
    namespace = parsed(built, argv, out, err)
    if isinstance(namespace, (int, Shown)):
        return namespace
    given = cast("dict[str, object]", vars(namespace))
    chosen = given["command"]
    if not isinstance(chosen, str):
        return _no_command(built, as_json=given["json"] is True)
    try:
        settings = source.read()
    except InvalidRequestError as error:
        return failure(error, PLAIN, as_json=given["json"] is True)
    style = _style(err, settings, Colour(str(given["color"])))
    asked = _Chosen(chosen, namespace, given["json"] is True, style)
    say(err, former_home(settings.home, chosen, platform, style))
    found = _logged(asked, settings, host, _live(err, settings, style, platform, host.clock))
    if not settings.update_check or asked.json or not is_terminal(err):
        return found
    _shown(found, out, err)
    say(err, notice(settings.home, _version(), style, host.checking))
    return found.code


def _shown(found: Shown, out: TextIO | None, err: TextIO | None) -> None:
    write_results(out, map(printable_text, found.results) if is_terminal(out) else found.results)
    say(err, found.messages)


def _given(settings: Settings) -> Settings:
    return settings


def _refused(error: InvalidRequestError) -> Settings:
    raise error


def run(argv: Sequence[str], settings: Settings, out: TextIO | None, err: TextIO | None, host: Host = HOST) -> int:
    return _answered(argv, SettingsSource(partial(_given, settings), settings.user, settings.cwd), (out, err), host)


type Streams = tuple[TextIO | None, TextIO | None]


def _foreseen(argv: Sequence[str], source: SettingsSource, streams: Streams, host: Host) -> int:
    out, err = streams
    try:
        found = _ran(argv, source, (out, err), host)
        if isinstance(found, int):
            return found
        _shown(found, out, err)
    except ReaderLeftError as left:
        let_go(left.stream)
        return FAILED
    except OSError as error:
        say(err, failure(error, PLAIN).messages)
        return FAILED
    except StoppedError as stopped:
        say(err, stopped.said)
        return INTERRUPTED
    except KeyboardInterrupt:
        return INTERRUPTED
    return found.code


def _unbroken(argv: Sequence[str], source: SettingsSource, streams: Streams, host: Host) -> int:
    try:
        return _foreseen(argv, source, streams, host)
    except RecursionError:
        raise
    except Exception as error:
        raise InternalError(f"sift failed: {type(error).__name__}: {error}", UNFORESEEN_REMEDY) from error


def _answered(argv: Sequence[str], source: SettingsSource, streams: Streams, host: Host) -> int:
    out, err = streams
    for stream in (out, err):
        utf8(stream)
    try:
        return _unbroken(argv, source, streams, host)
    except InternalError as failed:
        shown = unforeseen(failed, PLAIN, as_json=asked_json([each for each in argv if encodable(each)]))
        write_results(out, shown.results)
        say(err, shown.messages)
        return shown.code


def main(argv: Sequence[str] | None = None, read_settings: Callable[[], Settings] = from_environment) -> None:
    given = sys.argv[1:] if argv is None else argv
    try:
        settings = read_settings()
    except InvalidRequestError as error:
        source = SettingsSource(partial(_refused, error), user_folder(), Path.cwd())
        raise SystemExit(_answered(given, source, (sys.stdout, sys.stderr), HOST)) from None
    raise SystemExit(run(given, settings, sys.stdout, sys.stderr))


if TYPE_CHECKING:
    from importlib import metadata as _metadata

    _METADATA: Metadata = _metadata
