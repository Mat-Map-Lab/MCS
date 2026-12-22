// What plugins draw on a map (plugins/pluginServices.ts `pluginMapStore`): GeoJSON overlays and
// markers, from a plugin's service or its page. Overlays are styled by their features'
// simplestyle properties (`stroke`, `stroke-width`, `stroke-opacity`, `fill`, `fill-opacity`,
// `marker-color`), else the theme's accent; each carries "Plugin: <name>" as its attribution.
// A draggable marker reports where the user dropped it to the plugin that placed it.
import { t } from "@lingui/core/macro";
import { type ExpressionSpecification, type FilterSpecification, type GeoJSONSource, type Map as MlMap, Marker } from "maplibre-gl";
import type { GeoJSON } from "geojson";
import { themeStore } from "../../core/theme";
import { pluginsStore } from "../../plugins/pluginStore";
import { markerMoved, pluginMapStore } from "../../plugins/pluginServices";
import { escapeHtml } from "./customTiles";
import { onStyleReady } from "./styleReady";

/** A layer's color: the feature's simplestyle property if it is a color, else `fallback`. */
const color = (prop: string, fallback: string): ExpressionSpecification => [
  "case",
  ["all", ["has", prop], ["==", ["typeof", ["get", prop]], "string"]],
  ["to-color", ["get", prop], fallback],
  fallback,
];
const num = (prop: string, fallback: number, min: number, max: number): ExpressionSpecification => [
  "case",
  ["==", ["typeof", ["get", prop]], "number"],
  ["max", min, ["min", max, ["get", prop]]],
  fallback,
];
const isType = (...types: string[]): FilterSpecification => ["match", ["geometry-type"], types, true, false];

const pluginName = (id: string) => pluginsStore.get().list.find((p) => p.manifest?.id === id)?.manifest?.name ?? id;

/** The pin of a plugin marker: the theme accent (a feature color isn't given for markers). */
const pinSvg = (fill: string) =>
  `<svg width="22" height="30" viewBox="0 0 26 36" aria-hidden="true">` +
  `<path d="M13 1C6.4 1 1 6.3 1 12.8 1 21.6 13 35 13 35s12-13.4 12-22.2C25 6.3 19.6 1 13 1z" fill="${fill}" stroke="#000" stroke-opacity="0.6" stroke-width="1.5"/>` +
  `<circle cx="13" cy="13" r="4.5" fill="#000" fill-opacity="0.55"/></svg>`;

interface Drawn {
  /** The source and layer id prefix. */
  sid: string;
  geojson: unknown;
}

interface Pin {
  marker: Marker;
  label: HTMLElement;
  draggable: boolean;
}

let nextSid = 0;

export class PluginOverlay {
  private ready = false;
  private overlays = new Map<string, Drawn>();
  private pins = new Map<string, Pin>();
  private accent = themeStore.get().colors.accent;
  private unsubs: (() => void)[];

  constructor(private map: MlMap) {
    this.unsubs = [
      pluginMapStore.subscribe(() => this.draw()),
      themeStore.subscribe(() => this.retheme()),
      onStyleReady(map, () => {
        this.ready = true;
        this.draw();
      }),
    ];
    this.draw();
  }

  private draw() {
    const all = pluginMapStore.get();
    const wanted = new Map<string, [plugin: string, key: string]>();
    for (const [plugin, d] of Object.entries(all)) {
      for (const key of Object.keys(d.overlays)) wanted.set(`${plugin}\n${key}`, [plugin, key]);
    }
    if (this.ready) {
      for (const [k, o] of this.overlays) if (!wanted.has(k)) this.removeOverlay(k, o);
      for (const [k, [plugin, key]] of wanted) {
        const geojson = all[plugin].overlays[key];
        const had = this.overlays.get(k);
        if (had?.geojson === geojson) continue;
        if (had) {
          (this.map.getSource(had.sid) as GeoJSONSource | undefined)?.setData(geojson as GeoJSON);
          had.geojson = geojson;
        } else {
          this.addOverlay(k, plugin, geojson);
        }
      }
    }
    this.drawPins();
  }

  private addOverlay(k: string, plugin: string, geojson: unknown) {
    const sid = `plugin-overlay-${nextSid++}`;
    const a = this.accent;
    try {
      this.map.addSource(sid, { type: "geojson", data: geojson as GeoJSON, attribution: `Plugin: ${escapeHtml(pluginName(plugin))}` });
      this.map.addLayer({
        id: `${sid}-fill`,
        type: "fill",
        source: sid,
        filter: isType("Polygon", "MultiPolygon"),
        paint: { "fill-color": color("fill", a), "fill-opacity": num("fill-opacity", 0.2, 0, 1) },
      });
      this.map.addLayer({
        id: `${sid}-line`,
        type: "line",
        source: sid,
        filter: isType("LineString", "MultiLineString", "Polygon", "MultiPolygon"),
        layout: { "line-join": "round", "line-cap": "round" },
        paint: { "line-color": color("stroke", a), "line-width": num("stroke-width", 2, 0, 20), "line-opacity": num("stroke-opacity", 0.9, 0, 1) },
      });
      this.map.addLayer({
        id: `${sid}-point`,
        type: "circle",
        source: sid,
        filter: isType("Point", "MultiPoint"),
        paint: {
          "circle-color": color("marker-color", a),
          "circle-radius": 5,
          "circle-stroke-color": "#000",
          "circle-stroke-width": 1,
          "circle-stroke-opacity": 0.6,
        },
      });
    } catch (e) {
      // A shape MapLibre can't take is the plugin's problem; the map goes on.
      console.warn(`plugin ${plugin}: overlay not drawn`, e);
    }
    this.overlays.set(k, { sid, geojson });
  }

  private removeOverlay(k: string, o: Drawn) {
    for (const l of ["fill", "line", "point"]) if (this.map.getLayer(`${o.sid}-${l}`)) this.map.removeLayer(`${o.sid}-${l}`);
    if (this.map.getSource(o.sid)) this.map.removeSource(o.sid);
    this.overlays.delete(k);
  }

  private drawPins() {
    const all = pluginMapStore.get();
    const wanted = new Set<string>();
    for (const [plugin, d] of Object.entries(all)) {
      for (const [key, m] of Object.entries(d.markers)) {
        const k = `${plugin}\n${key}`;
        wanted.add(k);
        let pin = this.pins.get(k);
        if (pin && pin.draggable !== m.draggable) {
          pin.marker.remove();
          pin = undefined;
        }
        if (!pin) pin = this.addPin(k, plugin, key, m.draggable);
        // Not while the user holds it: the plugin's own echo would pull it back mid-drag.
        if (!pin.marker.getElement().classList.contains("dragging")) pin.marker.setLngLat([m.lon, m.lat]);
        pin.label.textContent = m.label;
        pin.label.hidden = !m.label;
        const name = m.label || key.slice(key.indexOf(":") + 1);
        const pluginTitle = pluginName(plugin);
        pin.marker.getElement().title = m.draggable ? t`${name} (${pluginTitle}): drag to move` : `${name} (${pluginTitle})`;
      }
    }
    for (const [k, pin] of this.pins) {
      if (!wanted.has(k)) {
        pin.marker.remove();
        this.pins.delete(k);
      }
    }
  }

  private addPin(k: string, plugin: string, key: string, draggable: boolean): Pin {
    const el = document.createElement("div");
    el.className = "map-plugin-pin";
    el.innerHTML = pinSvg(this.accent);
    const label = document.createElement("span");
    label.className = "map-plugin-label";
    el.appendChild(label);
    const marker = new Marker({ element: el, anchor: "bottom", draggable }).setLngLat([0, 0]);
    if (draggable) {
      marker.on("dragstart", () => el.classList.add("dragging"));
      marker.on("dragend", () => {
        el.classList.remove("dragging");
        const p = marker.getLngLat().wrap();
        markerMoved(plugin, key, p.lat, p.lng);
      });
    }
    marker.addTo(this.map);
    const pin = { marker, label, draggable };
    this.pins.set(k, pin);
    return pin;
  }

  /** The theme changed: overlays without their own colors, and pins, follow its accent. */
  private retheme() {
    const a = themeStore.get().colors.accent;
    if (a === this.accent) return;
    this.accent = a;
    for (const [, pin] of this.pins) pin.marker.getElement().querySelector("path")?.setAttribute("fill", a);
    if (!this.ready) return;
    for (const [, o] of this.overlays) {
      if (!this.map.getSource(o.sid)) continue;
      this.map.setPaintProperty(`${o.sid}-fill`, "fill-color", color("fill", a));
      this.map.setPaintProperty(`${o.sid}-line`, "line-color", color("stroke", a));
      this.map.setPaintProperty(`${o.sid}-point`, "circle-color", color("marker-color", a));
    }
  }

  remove() {
    this.unsubs.forEach((u) => u());
    this.pins.forEach((p) => p.marker.remove());
    this.pins.clear();
    if (this.map.style) for (const [k, o] of this.overlays) this.removeOverlay(k, o);
  }
}
