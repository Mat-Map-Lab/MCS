"""A small helper for MCS plugin services in Python 3.8+ (plugin protocol 2).

Standard library only: copy this file next to your plugin. MCS talks to a service in JSON, one
object per line, on its standard input and output; see docs/plugins.md in the MCS repository.

    from mcs_plugin import Mcs

    mcs = Mcs()

    @mcs.on("hello")
    def hello(msg):
        mcs.send({"type": "subscribe", "topics": ["telemetry"], "hz": 2})

    @mcs.on("telemetry")
    def telemetry(msg):
        mcs.status(f"{len(msg['vehicles'])} vehicles")

    mcs.run()
"""

import json
import sys
import traceback


class Mcs:
    def __init__(self):
        self._handlers = {}
        # MCS speaks UTF-8 with "\n" line ends; Windows' default for a pipe is neither.
        sys.stdin.reconfigure(encoding="utf-8")
        sys.stdout.reconfigure(encoding="utf-8", newline="\n")

    def on(self, type_):
        """Decorator: handle messages of this type from MCS ("hello", "telemetry", "uiAction", ...)."""

        def register(handler):
            self._handlers[type_] = handler
            return handler

        return register

    def send(self, msg):
        """Send one message to MCS."""
        sys.stdout.write(json.dumps(msg, separators=(",", ":")) + "\n")
        sys.stdout.flush()

    def status(self, text):
        """One line about what the plugin is doing (SETTINGS > Plugins, its panels)."""
        self.send({"type": "status", "text": str(text)})

    def log(self, text, level="info"):
        """A line in MCS's system log ("info" or "warn")."""
        self.send({"type": "log", "level": level, "text": str(text)})

    def run(self):
        """Handle MCS's messages until it says stop or closes (returns then)."""
        for line in sys.stdin:
            try:
                msg = json.loads(line)
            except ValueError:
                continue
            handler = self._handlers.get(msg.get("type"))
            try:
                if handler:
                    handler(msg)
            except Exception:
                self.log(traceback.format_exc(), "warn")
            # MCS asks once, then ends the process 2 s later.
            if msg.get("type") == "stop":
                return
