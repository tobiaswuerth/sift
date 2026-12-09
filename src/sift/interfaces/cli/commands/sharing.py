from collections.abc import Mapping
from types import MappingProxyType

from sift.interfaces.acts.sharing import CONNECT, DISCONNECT, SHARE, UNSHARE
from sift.interfaces.cli.commands.making import command
from sift.interfaces.cli.context import Command
from sift.interfaces.cli.shown import collections as shown
from sift.interfaces.cli.shown import sharing as shown_sharing

COMMANDS: Mapping[str, Command] = MappingProxyType(
    {
        "share": command(SHARE, shown.shared),
        "unshare": command(UNSHARE, shown.shared),
        "connect": command(CONNECT, shown_sharing.connected),
        "disconnect": command(DISCONNECT, shown_sharing.disconnected),
    }
)
