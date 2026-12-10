// A color the user gave a button (Actions tab tiles, their own buttons / switches): stored as
// "#rrggbb", drawn by `.btn-color` in styles.css with black or white text, whichever reads better.
import type { CSSProperties } from "react";

/** Reboot Vehicle's color unless the user gives it another (user choice). */
export const REBOOT_COLOR = "#c084fc";

/** The colors MCS's own buttons have (in the default theme), to pick from. */
export const BUTTON_COLORS: { color: string; label: string }[] = [
  { color: "#5d8a26", label: "Green (Execute, Disarm)" },
  { color: "#1d6b30", label: "Dark green (Servos Active)" },
  { color: "#6a2020", label: "Dark red (Arm)" },
  { color: "#b42318", label: "Red (Servos Safed)" },
  { color: "#e04040", label: "Bright red (asking to confirm)" },
  { color: "#6b3a0c", label: "Brown (fence tools)" },
  { color: "#ffe14d", label: "Yellow (Mission)" },
  { color: "#3ddc84", label: "Light green (Fence)" },
  { color: REBOOT_COLOR, label: "Purple (Reboot Vehicle, Rally)" },
  { color: "#00e5ff", label: "Cyan (Overlay)" },
  { color: "#30343a", label: "Gray (ordinary buttons)" },
  { color: "#1a1c1e", label: "Black (input boxes)" },
];

/** A stored or imported color, or null when it isn't one. */
export function validColor(c: unknown): string | null {
  return typeof c === "string" && /^#[0-9a-f]{6}$/i.test(c) ? c.toLowerCase() : null;
}

/** Black or white, whichever has more contrast on `color` (WCAG relative luminance). */
export function textOn(color: string): "#000" | "#fff" {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const v = parseInt(color.slice(i, i + 2), 16) / 255;
    return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  });
  const lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
  return (lum + 0.05) / 0.05 > 1.05 / (lum + 0.05) ? "#000" : "#fff";
}

/** Class and style for a button of this color, or for what is around it (nothing for none). */
export function buttonColor(c: string | null | undefined): { className: string; style?: CSSProperties } {
  const color = validColor(c);
  if (!color) return { className: "" };
  return { className: "btn-color", style: { "--btn-color": color, "--btn-text": textOn(color) } as CSSProperties };
}
