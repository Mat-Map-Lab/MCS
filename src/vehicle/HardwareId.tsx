// VEHICLE > Hardware ID (ArduPilot), after Mission Planner's HW ID page: every sensor the
// autopilot found (compasses, accelerometers, gyros, barometers, airspeed), each with its device
// id decoded into protocol, bus, address and chip. Read-only: the ids are set by the autopilot at
// boot. Beyond Mission Planner: compass priorities, priority compasses missing at the last boot,
// and Copy table (tab-separated, for a forum post or a spreadsheet).
import { toast } from "../shell/toast";
import { hardwareRows, hardwareText, hex } from "./sensorIds";
import { Px4Note, SetupSection, SetupToolbar, useSetupState } from "./setupKit";

export function HardwareId() {
  const st = useSetupState(1000);
  if (st.firmware === "Px4") return <Px4Note what="Hardware ID" />;
  const rows = hardwareRows((name) => st.s.byName.get(name)?.value);
  const copy = () =>
    (navigator.clipboard?.writeText(hardwareText(rows)) ?? Promise.reject(new Error("no clipboard"))).then(
      () => toast("Hardware ids copied (tab-separated)"),
      () => toast("Couldn't copy to the clipboard"),
    );

  return (
    <div className="param-page setup-page">
      <SetupToolbar st={st} what="sensors" readOnly>
        <button disabled={!rows.length} onClick={copy} title="Copy the table as tab-separated text, for a forum post or a spreadsheet">
          Copy table
        </button>
      </SetupToolbar>
      <div className="setup-scroll">
        {rows.length === 0 ? (
          <div className="panel-empty">{st.s.params.length ? "No sensor ids in the parameters (COMPASS_DEV_ID, INS_ACC_ID, BARO1_DEVID…)." : "Read the parameters to see the sensors."}</div>
        ) : (
          <SetupSection title="Sensors found at the last boot">
            <p className="setup-help muted">From the autopilot's device id parameters (read-only). Address is the I2C address, or the node id on DroneCAN.</p>
            <table className="setup-table">
              <thead>
                <tr>
                  <th>Sensor</th>
                  <th>Chip</th>
                  <th>Protocol</th>
                  <th>Bus</th>
                  <th>Address</th>
                  <th>Device ID</th>
                  <th>Parameter</th>
                  <th />
                </tr>
              </thead>
              <tbody>
                {rows.map((r) => (
                  <tr key={r.param}>
                    <td>{r.sensor}</td>
                    <td>{r.chip}</td>
                    <td>{r.protocol}</td>
                    <td>{r.bus}</td>
                    <td>{r.address === null ? <span className="muted">–</span> : r.protocol === "DroneCAN" ? `node ${r.address}` : hex(r.address)}</td>
                    <td>
                      {r.id} <span className="muted">({hex(r.id, 6)})</span>
                    </td>
                    <td className="muted">{r.param}</td>
                    <td className={r.note.includes("not found") ? "warn-text" : "muted"}>{r.note}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </SetupSection>
        )}
      </div>
    </div>
  );
}
