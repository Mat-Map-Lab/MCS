// SVG vehicle icons for the map (pointing north; the marker is rotated to the heading).
import type { VehicleClass } from "../../core/types";

const PLANE = `<path d="M16 2 L18 12 L30 18 L30 20 L18 17 L17.5 25 L21 28 L21 30 L16 28.5 L11 30 L11 28 L14.5 25 L14 17 L2 20 L2 18 L14 12 Z"/>`;
const COPTER = `<path d="M8 8 L24 24 M24 8 L8 24" stroke="currentColor" stroke-width="3" fill="none"/>
  <circle cx="7" cy="7" r="5"/><circle cx="25" cy="7" r="5"/><circle cx="7" cy="25" r="5"/><circle cx="25" cy="25" r="5"/>
  <path d="M16 5 L21 15 L11 15 Z" fill="#ff3030"/>`;
const ARROW = `<path d="M16 2 L27 29 L16 23 L5 29 Z"/>`;

export function vehicleSvg(cls: VehicleClass, color: string): string {
  const body = cls === "plane" || cls === "vtol" ? PLANE : cls === "copter" || cls === "heli" ? COPTER : ARROW;
  return `<svg viewBox="0 0 32 32" width="40" height="40" style="color:${color}" fill="currentColor" stroke="#000" stroke-width="1.2" stroke-linejoin="round">${body}</svg>`;
}
