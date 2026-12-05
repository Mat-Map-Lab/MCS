// "Antenna LOS" panel (plugins phase 0): runs the AntennaLOS plugin on the PLAN mission and
// shows the page it made. The page runs in a sandboxed iframe from its own origin
// (mcsplugin://): scripts only, no access to MCS, Tauri or the network (CSP from
// src-tauri/src/plugins.rs).
import { useStore } from "../../core/store";
import { antennaLosStore, cancelPlugin, runAntennaLos } from "../../plugins/pluginStore";

export function AntennaLosPanel() {
  const { running, status, failed, page } = useStore(antennaLosStore);
  return (
    <div className="plugin-panel">
      <div className="plugin-bar">
        <button disabled={running} onClick={() => void runAntennaLos()} title="Line of sight from the ground antenna along the PLAN mission">
          Run on mission
        </button>
        <button disabled={!running} onClick={cancelPlugin}>Cancel</button>
        <span className={failed ? "plugin-status plugin-failed" : "plugin-status"} title={status}>{status}</span>
      </div>
      {page ? (
        <iframe className="plugin-frame" src={page} sandbox="allow-scripts" title="Antenna LOS" />
      ) : (
        <div className="plugin-empty muted">
          Shows where terrain blocks the line of sight from the ground antenna to the aircraft along the mission. Uses the
          terrain in MCS's data folder (downloading missing squares while the maps are online).
        </div>
      )}
    </div>
  );
}
