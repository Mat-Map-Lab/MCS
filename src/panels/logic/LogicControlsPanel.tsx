// "Logic Controls" tab: the user's buttons and switches (made on CONFIG > Logic Functions) to press
// during a flight, plus a light for every logic function so it's visible which ones are active.
// Tiles have a fixed width (they move to the next row rather than stretch, so names don't re-wrap
// while the panel is resized); each name gets the largest font that fits its tile.
import { useLayoutEffect, useRef } from "react";
import { useStore } from "../../core/store";
import { activeStore, controlsStore, pressButton, pressedStore, rulesStore, setSwitch, switchStore } from "../../logic/engine";
import { openConfigPage } from "../../shell/navigation";

const MAX_FONT = 16;
const MIN_FONT = 10;
const MAX_LINES = 2;
const LINE_HEIGHT = 1.15;

/** A control's name at the largest font size (MIN_FONT..MAX_FONT) that fits the tile in at most
 *  two lines, breaking only between words (never inside "ARSPD_AUTOCAL"). */
function FitName({ text }: { text: string }) {
  const ref = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    let lastWidth = -1;
    const fit = () => {
      const w = el.clientWidth;
      if (!w || w === lastWidth) return; // hidden, or nothing changed
      lastWidth = w;
      let size = MAX_FONT;
      for (; size > MIN_FONT; size -= 0.5) {
        el.style.fontSize = `${size}px`;
        const fitsWidth = el.scrollWidth <= el.clientWidth + 0.5;
        const fitsLines = el.scrollHeight <= size * LINE_HEIGHT * MAX_LINES + 1;
        if (fitsWidth && fitsLines) break;
      }
      el.style.fontSize = `${size}px`;
    };
    fit();
    const ro = new ResizeObserver(fit); // only fires when the tile is first shown (width is fixed)
    ro.observe(el);
    return () => ro.disconnect();
  }, [text]);
  return (
    <span ref={ref} className="logic-panel-name" title={text}>
      {text}
    </span>
  );
}

export function LogicControlsPanel() {
  const controls = useStore(controlsStore);
  const switches = useStore(switchStore);
  const pressed = useStore(pressedStore);
  const rules = useStore(rulesStore);
  const active = useStore(activeStore);
  const enabled = rules.filter((r) => r.enabled);

  return (
    <div className="logic-panel">
      {controls.length ? (
        <div className="logic-panel-controls">
          {controls.map((c) =>
            c.type === "button" ? (
              <button key={c.id} className={`logic-panel-button ${pressed[c.id] ? "pressed" : ""}`} onClick={() => pressButton(c.id)} title="Button">
                <FitName text={c.name || "(unnamed)"} />
              </button>
            ) : (
              <button
                key={c.id}
                className={`logic-panel-switch ${switches[c.id] ? "on" : ""}`}
                onClick={() => setSwitch(c.id, "toggle")}
                title={switches[c.id] ? "Switch is ON: click to turn off" : "Switch is OFF: click to turn on"}
              >
                <FitName text={c.name || "(unnamed)"} />
                <span className="logic-panel-state">
                  <span className="logic-panel-led" />
                  {switches[c.id] ? "ON" : "OFF"}
                </span>
              </button>
            ),
          )}
        </div>
      ) : (
        <p className="muted small logic-panel-empty">No buttons or switches yet.</p>
      )}
      {enabled.length > 0 && (
        <div className="logic-panel-lights">
          {enabled.map((r) => (
            <span key={r.id} className={`logic-panel-light ${active[r.id] ? "on" : ""}`} title={active[r.id] ? "Active now" : "Not active"}>
              <span className="logic-dot" /> {r.name || "(unnamed)"}
            </span>
          ))}
        </div>
      )}
      <button className="logic-panel-edit" onClick={() => openConfigPage("logic")}>
        Edit logic functions, buttons and switches…
      </button>
    </div>
  );
}
