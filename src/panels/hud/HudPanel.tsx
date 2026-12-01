// HUD panel on the DATA screen: the shared HUD canvas plus the details popups opened by its
// clickable widgets (Not Ready to Arm, EKF, VIBE). The layout is edited on the LAYOUT screen.
import { useState } from "react";
import { HudCanvas } from "./HudCanvas";
import { EkfPopup, PrearmPopup, VibePopup } from "./HudPopups";

type PopupId = "prearm" | "ekf" | "vibe";

export function HudPanel() {
  const [popup, setPopup] = useState<PopupId | null>(null);
  const close = () => setPopup(null);
  return (
    <div className="hud-host">
      <HudCanvas onWidgetClick={(id) => setPopup((p) => (p === id ? null : (id as PopupId)))} />
      {popup === "prearm" && <PrearmPopup onClose={close} />}
      {popup === "ekf" && <EkfPopup onClose={close} />}
      {popup === "vibe" && <VibePopup onClose={close} />}
    </div>
  );
}
