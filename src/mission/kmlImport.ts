// "Load KML": pick a Google Earth .kml / .kmz file, then choose what it becomes:
//   - inclusion zone: its polygons become fence polygons the vehicle must stay inside
//     (holes become exclusion polygons);
//   - exclusion zone: its polygons become fence polygons the vehicle must stay out of;
//   - overlay: every shape is drawn as fixed lines on the maps (reference only, never sent).
import { open } from "@tauri-apps/plugin-dialog";
import { api } from "../core/api";
import { logMessage } from "../core/telemetry";
import type { KmlShape } from "../core/types";
import { addOverlay, describeShapes } from "./overlays";
import { appendItems, newPolygonId, newVertex, setPlanMode } from "./planStore";

export type KmlChoice = "inclusion" | "exclusion" | "overlay";

const KML_FILTERS = [{ name: "Google Earth (KML / KMZ)", extensions: ["kml", "kmz"] }];

/** Adds the polygons as fence zones (one undo step). Returns a one-line summary. */
export function importKmlAsFence(shapes: KmlShape[], inclusion: boolean): string {
  const items: ReturnType<typeof newVertex>[] = [];
  let zones = 0;
  let holes = 0;
  const add = (ring: [number, number][], incl: boolean) => {
    const poly = newPolygonId();
    for (const [lat, lon] of ring) items.push(newVertex(lat, lon, poly, incl));
  };
  for (const s of shapes) {
    if (s.type !== "polygon") continue;
    add(s.outer, inclusion);
    zones++;
    // A hole in an inclusion zone is somewhere the vehicle must not go: an exclusion polygon.
    // (A hole in an exclusion zone can't be expressed as a fence, so it is left out.)
    if (inclusion) {
      for (const h of s.holes) add(h, false);
      holes += s.holes.length;
    }
  }
  if (!items.length) throw new Error("the file has no polygons to use as fence zones");
  appendItems(items, "fence");
  const skipped = shapes.filter((s) => s.type !== "polygon").length;
  const kind = inclusion ? "inclusion" : "exclusion";
  return (
    `added ${zones} ${kind} zone${zones === 1 ? "" : "s"}` +
    (holes ? ` and ${holes} exclusion zone${holes === 1 ? "" : "s"} (holes)` : "") +
    ` to the fence (${items.length} corners)` +
    (skipped ? `; ${skipped} line/point shape${skipped === 1 ? "" : "s"} left out (load as an overlay to see them)` : "")
  );
}

/** The whole "Load KML" flow, started from a button in `doc`'s window. */
export async function loadKml(doc: Document = document): Promise<void> {
  const path = await open({ filters: KML_FILTERS, multiple: false, directory: false });
  if (typeof path !== "string") return;
  const shapes = await api.kmlLoadFile(path);
  const file = path.split(/[\\/]/).pop() ?? path;
  if (!shapes.length) throw new Error(`${file} has no polygons, lines or points`);
  const choice = await askKmlChoice(doc, file, shapes);
  if (!choice) return;
  if (choice === "overlay") {
    const name = file.replace(/\.(kml|kmz)$/i, "");
    addOverlay(name, path, shapes);
    setPlanMode("overlay");
    logMessage(`${file}: loaded as a map overlay (${describeShapes(shapes)})`);
  } else {
    const summary = importKmlAsFence(shapes, choice === "inclusion");
    setPlanMode("fence");
    logMessage(`${file}: ${summary}`);
  }
}

/** Modal with the three choices. Plain DOM so it works in popped-out windows too. */
function askKmlChoice(doc: Document, file: string, shapes: KmlShape[]): Promise<KmlChoice | null> {
  return new Promise((resolve) => {
    const polygons = shapes.filter((s) => s.type === "polygon").length;
    const backdrop = doc.createElement("div");
    backdrop.className = "modal-backdrop";
    const box = doc.createElement("div");
    box.className = "modal kml-dialog";
    box.setAttribute("role", "dialog");
    backdrop.appendChild(box);

    const h = doc.createElement("h3");
    h.textContent = "Load KML";
    const p = doc.createElement("p");
    p.className = "muted";
    p.textContent = `${file}: ${describeShapes(shapes)}`;
    box.append(h, p);

    const done = (c: KmlChoice | null) => {
      doc.removeEventListener("keydown", onKey, true);
      backdrop.remove();
      resolve(c);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        done(null);
      }
    };
    doc.addEventListener("keydown", onKey, true);
    backdrop.addEventListener("mousedown", (e) => e.target === backdrop && done(null));

    const option = (c: KmlChoice, label: string, hint: string, enabled: boolean) => {
      const b = doc.createElement("button");
      b.className = `kml-option kml-${c}`;
      b.disabled = !enabled;
      const t = doc.createElement("b");
      t.textContent = label;
      const s = doc.createElement("span");
      s.textContent = hint;
      b.append(t, s);
      b.addEventListener("click", () => done(c));
      box.appendChild(b);
      return b;
    };
    const noPoly = "No polygons in this file";
    const first = option(
      "inclusion",
      "Load as inclusion zone",
      polygons ? `Fence: the vehicle must stay inside ${polygons === 1 ? "this polygon" : `these ${polygons} polygons`}` : noPoly,
      polygons > 0,
    );
    option(
      "exclusion",
      "Load as exclusion zone",
      polygons ? `Fence: the vehicle must stay out of ${polygons === 1 ? "this polygon" : `these ${polygons} polygons`}` : noPoly,
      polygons > 0,
    );
    const overlay = option("overlay", "Load as overlay", "Draw it on the maps as fixed lines, for reference only (not sent to the vehicle)", true);
    const cancel = doc.createElement("button");
    cancel.className = "kml-cancel";
    cancel.textContent = "Cancel";
    cancel.addEventListener("click", () => done(null));
    box.appendChild(cancel);

    doc.body.appendChild(backdrop);
    (polygons ? first : overlay).focus();
  });
}
