// SIMULATE "Simulator Log" panel: what the simulator start / download / stop reported.
import { useEffect, useRef } from "react";
import { t } from "@lingui/core/macro";
import { useStore } from "../../core/store";
import { sitlStore } from "../../sim/sitlStore";
import { WEB } from "../../core/platform";

export function SimLogPanel() {
  const { log } = useStore(sitlStore);
  const ref = useRef<HTMLDivElement>(null);
  // Follow new lines unless the user scrolled up to read.
  useEffect(() => {
    const el = ref.current;
    if (el && el.scrollHeight - el.scrollTop - el.clientHeight < 40) el.scrollTop = el.scrollHeight;
  }, [log]);
  return (
    <div ref={ref} className="sim-log">
      {log.length === 0 && (
        <div className="muted">
          {WEB
            ? t`The web demo simulates its plane in this browser: Start puts it at the start position, on the ground and disarmed.`
            : t`The first start uses the simulator that came with MCS (the stable version of every vehicle except Heli) or downloads it (about 15 MB) from firmware.ardupilot.org. Later starts work offline.`}
        </div>
      )}
      {log.map((l, i) => (
        <div key={i}>{l}</div>
      ))}
    </div>
  );
}
