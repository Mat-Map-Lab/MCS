// A HUD tab's settings, in the tab's right-click menu (PanelDef.tabSettings): what the HUD is drawn
// over. Loaded at startup with the registry: keep it small.
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { WEB } from "../../core/platform";
import { getSetting, setSetting } from "../../core/settings";
import { openSystemPage } from "../../shell/navigation";
import { instanceKey } from "../instances";
import { videoStreams } from "../video/source";
import { HORIZON, HUD_BACKGROUND_KEY, SYNTHETIC, backgroundOf, backgroundValue, videoChoices } from "./hudBackground";

export function HudTabSettings({ panelId, done }: { panelId: string; done: () => void }) {
  const key = instanceKey(HUD_BACKGROUND_KEY, panelId);
  const streams = videoStreams();
  const current = backgroundValue(backgroundOf(getSetting(key, getSetting<string>(HUD_BACKGROUND_KEY, HORIZON)), streams));
  const choices = [{ value: HORIZON, label: t`Horizon` }, { value: SYNTHETIC, label: t`Synthetic Vision` }, ...videoChoices(streams)];
  return (
    <div className="tab-setting" role="group" aria-label={t({ message: "Background", context: "what the HUD is drawn over" })}>
      <div className="tab-setting-label">
        <Trans context="what the HUD is drawn over">Background</Trans>
      </div>
      {choices.map((c) => (
        <button
          key={c.value}
          role="menuitemradio"
          aria-checked={c.value === current}
          className={c.value === current ? "checked" : undefined}
          onClick={() => {
            setSetting(key, c.value);
            done();
          }}
        >
          {c.label}
        </button>
      ))}
      {!WEB && (
        <button
          role="menuitem"
          onClick={() => {
            openSystemPage("video");
            done();
          }}
        >
          {streams.length ? <Trans>Edit video streams…</Trans> : <Trans>Add a video stream…</Trans>}
        </button>
      )}
    </div>
  );
}
