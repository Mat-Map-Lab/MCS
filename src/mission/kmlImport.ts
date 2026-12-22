// "Load KML": pick a Google Earth .kml / .kmz file, then choose what it becomes:
//   - inclusion zone: its polygons become fence polygons the vehicle must stay inside
//     (holes become exclusion polygons);
//   - exclusion zone: its polygons become fence polygons the vehicle must stay out of;
//   - overlay: every shape is drawn as fixed lines on the maps (reference only, never sent).
import { plural, t } from "@lingui/core/macro";
import { open } from "@tauri-apps/plugin-dialog";
import { api } from "../core/api";
import { logMessage } from "../core/telemetry";
import type { KmlShape } from "../core/types";
import { addOverlay, describeShapes } from "./overlays";
import { appendItems, newPolygonId, newVertex, setPlanMode } from "./planStore";

export type KmlChoice = "inclusion" | "exclusion" | "overlay";

const kmlFilters = () => [{ name: t`Google Earth (KML / KMZ)`, extensions: ["kml", "kmz"] }];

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
  if (!items.length) throw new Error(t`the file has no polygons to use as fence zones`);
  appendItems(items, "fence");
  const skipped = shapes.filter((s) => s.type !== "polygon").length;
  const corners = items.length;
  const added = inclusion
    ? plural(zones, {
        one: `added # inclusion zone to the fence (${corners} corners)`,
        other: `added # inclusion zones to the fence (${corners} corners)`,
      })
    : plural(zones, {
        one: `added # exclusion zone to the fence (${corners} corners)`,
        other: `added # exclusion zones to the fence (${corners} corners)`,
      });
  const parts = [added];
  if (holes) parts.push(plural(holes, { one: "# hole made an exclusion zone", other: "# holes made exclusion zones" }));
  if (skipped)
    parts.push(
      plural(skipped, {
        one: "# line/point shape left out (load as an overlay to see them)",
        other: "# line/point shapes left out (load as an overlay to see them)",
      }),
    );
  return parts.join("; ");
}

/** The whole "Load KML" flow, started from a button in `doc`'s window. */
export async function loadKml(doc: Document = document): Promise<void> {
  const path = await open({ filters: kmlFilters(), multiple: false, directory: false });
  if (typeof path !== "string") return;
  const shapes = await api.kmlLoadFile(path);
  const file = path.split(/[\\/]/).pop() ?? path;
  if (!shapes.length) throw new Error(t`${file} has no polygons, lines or points`);
  const choice = await askKmlChoice(doc, file, shapes);
  if (!choice) return;
  if (choice === "overlay") {
    const name = file.replace(/\.(kml|kmz)$/i, "");
    addOverlay(name, path, shapes);
    setPlanMode("overlay");
    const described = describeShapes(shapes);
    logMessage(t`${file}: loaded as a map overlay (${described})`);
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
    h.textContent = t`Load KML`;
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
      const title = doc.createElement("b");
      title.textContent = label;
      const s = doc.createElement("span");
      s.textContent = hint;
      b.append(title, s);
      b.addEventListener("click", () => done(c));
      box.appendChild(b);
      return b;
    };
    const noPoly = t`No polygons in this file`;
    const first = option(
      "inclusion",
      t`Load as inclusion zone`,
      polygons
        ? plural(polygons, { one: "Fence: the vehicle must stay inside this polygon", other: "Fence: the vehicle must stay inside these # polygons" })
        : noPoly,
      polygons > 0,
    );
    option(
      "exclusion",
      t`Load as exclusion zone`,
      polygons
        ? plural(polygons, { one: "Fence: the vehicle must stay out of this polygon", other: "Fence: the vehicle must stay out of these # polygons" })
        : noPoly,
      polygons > 0,
    );
    const overlay = option("overlay", t`Load as overlay`, t`Draw it on the maps as fixed lines, for reference only (not sent to the vehicle)`, true);
    const cancel = doc.createElement("button");
    cancel.className = "kml-cancel";
    cancel.textContent = t`Cancel`;
    cancel.addEventListener("click", () => done(null));
    box.appendChild(cancel);

    doc.body.appendChild(backdrop);
    (polygons ? first : overlay).focus();
  });
}
