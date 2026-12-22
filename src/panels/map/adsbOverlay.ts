// Flight Map: ADS-B traffic (adsb.ts has the user's choices and the filter). Each aircraft is a
// marker turned to its heading, with an optional label under it; hovering one shows its details
// (ICAO address, callsign, squawk, altitude, speeds, heading, distance) in a box beside it,
// updated while the mouse stays. Redrawn when traffic arrives (2 Hz), the choices or units change,
// or the map turns; the selected vehicle's moves (range, alert color) at most once a second.
import { type Map as MlMap, Marker } from "maplibre-gl";
import { selectedSysidStore, trafficStore, vehicleStore } from "../../core/telemetry";
import { subscribeUnits } from "../../core/units";
import { ICON_PX, type AdsbSettings, type ShownAircraft, adsbIconSvg, filterTraffic, getAdsb, labelText, subscribeAdsb, tipRows } from "./adsb";

/** Most aircraft drawn at once (the nearest); more would only clutter the map and slow panning. */
export const MAX_DRAWN = 300;
/** Drawn faded when not heard for this long (s). */
const STALE_AFTER = 10;
const VEHICLE_REDRAW_MS = 1000;

interface Drawn {
  marker: Marker;
  icon: HTMLDivElement;
  label: HTMLDivElement;
  /** What the icon was drawn with; a change rebuilds it. */
  look: string;
  turns: boolean;
}

export class AdsbOverlay {
  private drawn = new Map<number, Drawn>();
  private shown = new Map<number, ShownAircraft>();
  private tip: HTMLDivElement;
  private hovered: number | null = null;
  private frame = 0;
  private lastDraw = 0;
  private unsubs: (() => void)[];

  constructor(private map: MlMap) {
    this.tip = document.createElement("div");
    this.tip.className = "adsb-tip";
    this.tip.hidden = true;
    map.getContainer().appendChild(this.tip);
    const schedule = () => this.schedule();
    this.unsubs = [
      trafficStore.subscribe(schedule),
      subscribeAdsb(schedule),
      subscribeUnits(schedule),
      selectedSysidStore.subscribe(schedule),
      vehicleStore.subscribe(() => {
        if (performance.now() - this.lastDraw > VEHICLE_REDRAW_MS) this.schedule();
      }),
    ];
    map.on("rotate", schedule);
    map.on("move", this.placeTip);
    this.unsubs.push(() => {
      map.off("rotate", schedule);
      map.off("move", this.placeTip);
    });
    this.draw();
  }

  private schedule() {
    if (!this.frame)
      this.frame = requestAnimationFrame(() => {
        this.frame = 0;
        this.draw();
      });
  }

  draw() {
    this.lastDraw = performance.now();
    const settings = getAdsb();
    const list = settings.show ? filterTraffic(trafficStore.get(), vehicleStore.get(), settings).slice(0, MAX_DRAWN) : [];
    this.shown = new Map(list.map((s) => [s.a.icao, s]));
    for (const [icao, d] of this.drawn) {
      if (!this.shown.has(icao)) {
        d.marker.remove();
        this.drawn.delete(icao);
      }
    }
    const bearing = this.map.getBearing();
    const px = Math.round(ICON_PX * settings.size);
    for (const s of list) {
      const color = s.alert ? settings.alertColor : settings.color;
      const look = `${settings.icon}|${s.a.category}|${color}|${px}`;
      let d = this.drawn.get(s.a.icao);
      if (!d || d.look !== look) {
        d?.marker.remove();
        d = this.make(s.a.icao, look, settings, s, color, px);
        this.drawn.set(s.a.icao, d);
      }
      d.marker.setLngLat([s.a.lon, s.a.lat]);
      d.icon.style.transform = d.turns ? `rotate(${(s.a.heading ?? 0) - bearing}deg)` : "";
      const text = labelText(s, settings);
      if (d.label.textContent !== text) d.label.textContent = text;
      d.label.hidden = text === "";
      d.marker.getElement().classList.toggle("stale", s.a.age > STALE_AFTER);
    }
    this.showTip();
  }

  private make(icao: number, look: string, settings: AdsbSettings, s: ShownAircraft, color: string, px: number): Drawn {
    const el = document.createElement("div");
    el.className = "map-adsb";
    const icon = document.createElement("div");
    icon.className = "map-adsb-icon";
    const { svg, turns } = adsbIconSvg(settings.icon, s.a.category, color, px);
    icon.innerHTML = svg;
    const label = document.createElement("div");
    label.className = "map-adsb-label";
    el.append(icon, label);
    el.onmouseenter = () => {
      this.hovered = icao;
      el.classList.add("hovered");
      this.showTip();
    };
    el.onmouseleave = () => {
      if (this.hovered === icao) this.hovered = null;
      el.classList.remove("hovered");
      this.showTip();
    };
    // The icon's center is on the aircraft; the label hangs below it.
    const marker = new Marker({ element: el, anchor: "top", offset: [0, -px / 2] }).setLngLat([s.a.lon, s.a.lat]).addTo(this.map);
    return { marker, icon, label, look, turns };
  }

  private showTip() {
    const s = this.hovered !== null ? this.shown.get(this.hovered) : undefined;
    if (!s) {
      this.tip.hidden = true;
      return;
    }
    const rows = tipRows(s);
    // Built from text nodes: the callsign comes off the air.
    this.tip.replaceChildren(
      ...rows.map(([k, v]) => {
        const row = document.createElement("div");
        row.textContent = k ? `${k}: ${v}` : v;
        return row;
      }),
    );
    this.tip.hidden = false;
    this.placeTip();
  }

  /** Beside the hovered aircraft, flipped to its left near the map's right edge. */
  private placeTip = () => {
    if (this.tip.hidden || this.hovered === null) return;
    const s = this.shown.get(this.hovered);
    if (!s) return;
    const p = this.map.project([s.a.lon, s.a.lat]);
    const box = this.map.getContainer();
    const gap = (ICON_PX * getAdsb().size) / 2 + 8;
    const w = this.tip.offsetWidth;
    const h = this.tip.offsetHeight;
    const left = p.x + gap + w > box.clientWidth ? p.x - gap - w : p.x + gap;
    const top = Math.min(Math.max(4, p.y - h / 2), Math.max(4, box.clientHeight - h - 4));
    this.tip.style.left = `${Math.max(4, left)}px`;
    this.tip.style.top = `${top}px`;
  };

  remove() {
    cancelAnimationFrame(this.frame);
    this.unsubs.forEach((u) => u());
    this.drawn.forEach((d) => d.marker.remove());
    this.drawn.clear();
    this.tip.remove();
  }
}
