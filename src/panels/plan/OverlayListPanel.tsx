// Overlay mode of the Mission panel: the KML overlays drawn on the maps, with show / hide,
// line color, name, zoom-to and remove. Overlays are reference lines only (see
// mission/overlays.ts): nothing here touches the mission, fence or rally points.
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useRef, useState } from "react";
import { useStore } from "../../core/store";
import { describeShapes, overlayStore, removeOverlay, updateOverlay, zoomToOverlay } from "../../mission/overlays";
import { ConfirmButton } from "../../shell/ConfirmButton";
import { LoadKmlButton } from "./MissionButtons";
import { PlanModeSwitch } from "./PlanModeSwitch";

/** A name, edited in place (taken on Enter or blur; Esc and an empty one keep the old). Also the
 *  ground stations' (GcsPanel). */
export function NameCell({ value, onCommit }: { value: string; onCommit: (v: string) => void }) {
  const [text, setText] = useState<string | null>(null);
  const cancelled = useRef(false);
  const commit = () => {
    // Escape blurs before its draft is cleared: the blur that follows isn't a commit.
    if (cancelled.current) {
      cancelled.current = false;
      return;
    }
    if (text !== null && text.trim() && text !== value) onCommit(text.trim());
    setText(null);
  };
  return (
    <input
      className="overlay-name"
      value={text ?? value}
      onFocus={(e) => {
        setText(value);
        e.target.select();
      }}
      onChange={(e) => setText(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") (e.target as HTMLInputElement).blur();
        if (e.key === "Escape") {
          cancelled.current = true;
          setText(null);
          (e.target as HTMLInputElement).blur();
        }
      }}
    />
  );
}

export function OverlayListPanel() {
  const overlays = useStore(overlayStore);
  const shown = overlays.filter((o) => o.visible).length;
  return (
    <div className="wp-table-panel">
      <div className="panel-toolbar">
        <PlanModeSwitch />
        <span className="toolbar-sep" />
        <LoadKmlButton compact />
        <span className="muted">
          {plural(overlays.length, {
            one: `# overlay, ${shown} shown · lines for reference only, never sent to the vehicle`,
            other: `# overlays, ${shown} shown · lines for reference only, never sent to the vehicle`,
          })}
        </span>
      </div>
      <div className="wp-table-scroll">
        {overlays.length > 0 && (
          <table className="wp-table overlay-table">
            <thead>
              <tr>
                <th title={t`Show on the maps`}>
                  <Trans context="column: show on the maps">Show</Trans>
                </th>
                <th>
                  <Trans>Color</Trans>
                </th>
                <th>
                  <Trans>Name</Trans>
                </th>
                <th>
                  <Trans>Contents</Trans>
                </th>
                <th>
                  <Trans>File</Trans>
                </th>
                <th></th>
              </tr>
            </thead>
            <tbody>
              {overlays.map((o) => (
                <tr key={o.id} className={o.visible ? "" : "hidden-overlay"}>
                  <td className="center">
                    <input type="checkbox" checked={o.visible} onChange={(e) => updateOverlay(o.id, { visible: e.target.checked })} />
                  </td>
                  <td className="center">
                    <input type="color" value={o.color} title={t`Line color`} onChange={(e) => updateOverlay(o.id, { color: e.target.value })} />
                  </td>
                  <td>
                    <NameCell value={o.name} onCommit={(name) => updateOverlay(o.id, { name })} />
                  </td>
                  <td className="muted">{describeShapes(o.shapes)}</td>
                  <td className="muted overlay-file" title={o.file}>
                    {o.file.split(/[\/]/).pop()}
                  </td>
                  <td className="row-actions">
                    <button title={t`Zoom the maps to this overlay`} onClick={() => zoomToOverlay(o.id)}>
                      <Trans context="button: zoom the maps to it">Zoom</Trans>
                    </button>
                    <ConfirmButton
                      keepSize={false}
                      confirmId="delete"
                      label="✕"
                      confirmLabel={t`Remove?`}
                      title={t`Remove this overlay from the maps`}
                      onConfirm={() => removeOverlay(o.id)}
                    />
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        {overlays.length === 0 && (
          <div className="panel-empty">
            <Trans>
              No overlays. <b>Load KML</b> and choose <b>Load as overlay</b> to draw a Google Earth file on the maps as fixed lines (airspace, boundaries,
              roads…).
            </Trans>
          </div>
        )}
      </div>
    </div>
  );
}
