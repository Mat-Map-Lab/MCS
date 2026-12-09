"""Breadcrumbs, an example MCS plugin in Python: it draws the vehicle's track on the MCS maps, puts
a "Base" marker the user can drag, reports the distance from the vehicle to it, and sends RTL when
its page asks. Started two ways (see mcs-plugin.json):

    python main.py page <run folder>   a run: puts the page in the run folder, then exits
    python main.py service             the service: talks to MCS until told to stop
"""

import math
import shutil
import sys
from pathlib import Path

from mcs_plugin import Mcs

HERE = Path(__file__).resolve().parent


def page(run_dir):
    shutil.copyfile(HERE / "page.html", Path(run_dir) / "page.html")
    print("Page ready")  # a run's output lines show as its progress


def service():
    mcs = Mcs()
    state = {"max_points": 300, "track": [], "base": None, "tracked": None}

    @mcs.on("hello")
    def hello(msg):
        state["max_points"] = int(msg["params"].get("trackLength", 300))
        if "telemetry" not in msg["granted"]:
            return mcs.status("Needs the telemetry permission (SYSTEM > Plugins)")
        mcs.send({"type": "subscribe", "topics": ["telemetry"], "hz": 2})
        mcs.status("Waiting for a vehicle")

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
        mcs.send({"type": "page", "data": {"sysid": v["sysid"], "mode": v["modeName"], "distanceM": distance_m}})

    # The user dragged the marker: it is where they left it.
    @mcs.on("markerMoved")
    def marker_moved(msg):
        if msg["id"] == "base":
            state["base"] = {"lat": msg["lat"], "lon": msg["lon"]}

    # The page's RTL button (sent here as {"type": "service", "data": ...}).
    @mcs.on("page")
    def from_page(msg):
        if (msg.get("data") or {}).get("action") == "rtl":
            command = {"type": "command", "id": "rtl", "kind": "rtl"}
            if state["tracked"] is not None:
                command["sysid"] = state["tracked"]
            mcs.send(command)

    # What became of the command: accepted, refused, or not sent (the user said no).
    @mcs.on("commandResult")
    def command_result(r):
        mcs.log(f"{r['what']}: {r['detail']}", "info" if r["ok"] else "warn")
        mcs.send({"type": "page", "data": {"result": f"{r['what']}: {r['detail']}"}})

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
    if sys.argv[1:2] == ["page"]:
        page(sys.argv[2])
    else:
        service()
