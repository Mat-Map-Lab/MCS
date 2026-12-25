"""Breadcrumbs, an example MCS plugin in Python: it draws the vehicle's track on the MCS maps, puts
a "Base" marker the user can drag, reports the distance from the vehicle to it, and sends RTL when
its panel's button is clicked. Started two ways (see mcs-plugin.json):

    python main.py legs <mission> <run folder>   a run: writes the mission's legs as its result, then exits
    python main.py service                       the service: talks to MCS until told to stop
"""

import json
import math
import sys
from pathlib import Path

from mcs_plugin import Mcs


def legs(mission, run_dir):
    """A run's result: a view without controls, written to the file named in the manifest."""
    # A .waypoints file: a heading, then a line per item: number, current, frame, command, 4 params, lat, lon, alt, ...
    lines = [line.split("\t") for line in Path(mission).read_text(encoding="utf-8").strip().splitlines()[1:]]
    points = [{"n": i[0], "command": int(i[3]), "lat": float(i[8]), "lon": float(i[9])} for i in lines]
    points = [p for p in points if p["command"] < 96 and (p["lat"] or p["lon"])]
    rows = [[f"{a['n']} to {b['n']}", meters(a, b)] for a, b in zip(points, points[1:])]
    items = [
        {"type": "value", "label": "Total", "value": sum(r[1] for r in rows), "quantity": "dist"},
        {"type": "table", "columns": [{"title": "Leg"}, {"title": "Length", "quantity": "dist"}], "rows": rows},
    ]
    (Path(run_dir) / "legs.json").write_text(json.dumps({"items": items}), encoding="utf-8")
    print(f"{len(rows)} legs")  # a run's output lines show as its progress


def service():
    mcs = Mcs()
    state = {"max_points": 300, "track": [], "base": None, "tracked": None, "revision": 0}
    shown = {"mode": "", "distance_m": None, "result": ""}

    def show():
        """What the panel shows: sent whole, whenever something in it changed."""
        tracked = state["tracked"]
        state["revision"] += 1
        items = [
            {"type": "text", "style": "muted", "text": "Waiting for a vehicle" if tracked is None else f"Vehicle {tracked}, {shown['mode']}"},
            {"type": "value", "label": "From base", "value": shown["distance_m"], "quantity": "dist"},
            {"type": "button", "id": "rtl", "label": "Return to launch", "enabled": tracked is not None},
            {"type": "text", "style": "muted", "text": shown["result"]},
        ]
        mcs.send({"type": "view", "view": {"revision": state["revision"], "items": items}})

    @mcs.on("hello")
    def hello(msg):
        state["max_points"] = int(msg["params"].get("trackLength", 300))
        if "telemetry" not in msg["granted"]:
            return mcs.status("Needs the telemetry permission (SETTINGS > Plugins)")
        mcs.send({"type": "subscribe", "topics": ["telemetry"], "hz": 2})
        mcs.status("Waiting for a vehicle")
        show()

    @mcs.on("telemetry")
    def telemetry(msg):
        v = next((v for v in msg["vehicles"] if v["connected"] and v["hasPosition"]), None)
        if v is None:
            return mcs.status("Waiting for a vehicle")
        if v["sysid"] != state["tracked"]:
            state["tracked"], state["track"] = v["sysid"], []
        track = state["track"]
        track.append([v["lon"], v["lat"]])  # GeoJSON order
        del track[: -state["max_points"]]
        if len(track) >= 2:
            line = {
                "type": "Feature",
                "properties": {"stroke": "#ff9800", "stroke-width": 3},
                "geometry": {"type": "LineString", "coordinates": track},
            }
            mcs.send({"type": "overlay", "id": "track", "geojson": line})
        if state["base"] is None:
            state["base"] = {"lat": v["lat"], "lon": v["lon"]}
            mcs.send({"type": "marker", "id": "base", **state["base"], "label": "Base", "draggable": True})
        distance_m = meters(v, state["base"])
        mcs.status(f"{v['modeName']}, {round(distance_m)} m from base")
        shown.update(mode=v["modeName"], distance_m=distance_m)
        show()

    # The user dragged the marker: it is where they left it.
    @mcs.on("markerMoved")
    def marker_moved(msg):
        if msg["id"] == "base":
            state["base"] = {"lat": msg["lat"], "lon": msg["lon"]}

    # A click in the panel.
    @mcs.on("uiAction")
    def action(msg):
        if msg["id"] == "rtl":
            command = {"type": "command", "id": "rtl", "kind": "rtl"}
            if state["tracked"] is not None:
                command["sysid"] = state["tracked"]
            mcs.send(command)

    # What became of the command: accepted, refused, or not sent (the user said no).
    @mcs.on("commandResult")
    def command_result(r):
        mcs.log(f"{r['what']}: {r['detail']}", "info" if r["ok"] else "warn")
        shown["result"] = f"{r['what']}: {r['detail']}"
        show()

    @mcs.on("refused")
    def refused(msg):
        mcs.log(f"refused {msg['what']}: {msg['why']}", "warn")

    mcs.run()


def meters(a, b):
    """Great-circle distance, m."""
    rad = math.pi / 180
    d_lat = (b["lat"] - a["lat"]) * rad
    d_lon = (b["lon"] - a["lon"]) * rad
    h = math.sin(d_lat / 2) ** 2 + math.cos(a["lat"] * rad) * math.cos(b["lat"] * rad) * math.sin(d_lon / 2) ** 2
    return 2 * 6371008.8 * math.asin(math.sqrt(h))


if __name__ == "__main__":
    if sys.argv[1:2] == ["legs"]:
        legs(sys.argv[2], sys.argv[3])
    else:
        service()
