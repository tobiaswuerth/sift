from collections.abc import Mapping
from types import MappingProxyType

from sift.interfaces.acts.sharing import SHARE, UNSHARE
from sift.interfaces.cli.commands.making import command
from sift.interfaces.cli.context import Command
from sift.interfaces.cli.shown import collections as shown

COMMANDS: Mapping[str, Command] = MappingProxyType(
    {"share": command(SHARE, shown.shared), "unshare": command(UNSHARE, shown.shared)}
)
