// "Logic Controls" tab: the user's buttons and switches (made on CONFIG > Logic Functions) to press
// during a flight, plus a light for every logic function so it's visible which ones are active.
import { useStore } from "../../core/store";
import { activeStore, controlsStore, pressButton, pressedStore, rulesStore, setSwitch, switchStore } from "../../logic/engine";
import { openConfigPage } from "../../shell/navigation";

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
                {c.name || "(unnamed)"}
              </button>
            ) : (
              <button
                key={c.id}
                className={`logic-panel-switch ${switches[c.id] ? "on" : ""}`}
                onClick={() => setSwitch(c.id, "toggle")}
                title={switches[c.id] ? "Switch is ON: click to turn off" : "Switch is OFF: click to turn on"}
              >
                <span className="logic-panel-led" />
                {c.name || "(unnamed)"}
                <span className="logic-panel-state">{switches[c.id] ? "ON" : "OFF"}</span>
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
