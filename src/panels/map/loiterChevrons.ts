// Chevrons along a loiter circle showing which way it is flown: a symbol layer placed along the
// circle's line, each chevron pointing the way the line's points run (circleRing puts them in
// the circle's direction). Icons only, so the map style needs no glyphs.
import type { ExpressionSpecification, FilterSpecification, Map as MlMap } from "maplibre-gl";

/** Chevron icon size in CSS pixels. */
const SIZE = 14;

/** Adds the chevron image in `color` to the map (once) and returns its name. */
function chevronImage(map: MlMap, color: string): string {
  const name = `loiter-chevron-${color}`;
  if (map.hasImage(name)) return name;
  const ratio = Math.max(1, Math.ceil(window.devicePixelRatio || 1));
  const px = SIZE * ratio;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = px;
  const ctx = canvas.getContext("2d");
  if (!ctx) return name; // no canvas (tests): the layer just shows nothing
  // Pointing right (east): a line-placed icon turns to follow the line's direction.
  const path = () => {
    ctx.beginPath();
    ctx.moveTo(px * 0.34, px * 0.2);
    ctx.lineTo(px * 0.68, px * 0.5);
    ctx.lineTo(px * 0.34, px * 0.8);
  };
  ctx.lineJoin = "round";
  ctx.lineCap = "round";
  // Dark outline under the colour so it reads on light imagery too.
  path();
  ctx.strokeStyle = "rgba(0, 0, 0, 0.65)";
  ctx.lineWidth = 4.5 * ratio;
  ctx.stroke();
  path();
  ctx.strokeStyle = color;
  ctx.lineWidth = 2.5 * ratio;
  ctx.stroke();
  map.addImage(name, ctx.getImageData(0, 0, px, px), { pixelRatio: ratio });
  return name;
}

/** Adds layer `id` drawing chevrons along the lines of `source` that pass `filter`. */
export function addLoiterChevrons(
  map: MlMap,
  opts: { id: string; source: string; color: string; filter?: FilterSpecification; opacity?: number | ExpressionSpecification },
) {
  if (map.getLayer(opts.id)) return;
  map.addLayer({
    id: opts.id,
    type: "symbol",
    source: opts.source,
    ...(opts.filter ? { filter: opts.filter } : {}),
    layout: {
      "symbol-placement": "line",
      "symbol-spacing": 90,
      "icon-image": chevronImage(map, opts.color),
      "icon-rotation-alignment": "map",
      "icon-keep-upright": false,
      "icon-allow-overlap": true,
      "icon-ignore-placement": true,
    },
    paint: { "icon-opacity": opts.opacity ?? 0.95 },
  });
}
