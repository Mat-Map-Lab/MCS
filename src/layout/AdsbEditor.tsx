// LAYOUT > ADS-B traffic: whether the Flight Map shows the aircraft the vehicle's ADS-B receiver
// hears, how they look (icon, size, colors, label) and which ones (distance, altitude, type).
// Choices are saved as they change (setting `adsb.display.v1`, panels/map/adsb.ts), in SI.
import { useThrottledStore } from "../core/store";
import { trafficStore, vehicleStore } from "../core/telemetry";
import { type Quantity, unit, useUnits } from "../core/units";
import {
  ADSB_GROUPS, type AdsbAltFilter, type AdsbIconStyle, type AdsbLabel, type AdsbSettings, DEFAULT_ADSB, HIDE_AFTER_CHOICES,
  ICON_PX, ICON_STYLES, LABELS, SIZE_RANGE, adsbIconSvg, countByGroup, filterTraffic, resetAdsb, setAdsb, useAdsb,
} from "../panels/map/adsb";
import type { AdsbCategory } from "../core/types";
import { UnitInput } from "../shell/UnitInput";
import "./adsb.css";
import "./layoutPage.css";

/** One aircraft of each type for the icon preview. */
const PREVIEW: { category: AdsbCategory; label: string }[] = [
  { category: "large", label: "Airliner" },
  { category: "light", label: "Light" },
  { category: "rotorcraft", label: "Helicopter" },
  { category: "glider", label: "Glider" },
  { category: "lighterThanAir", label: "Balloon" },
  { category: "uav", label: "Drone" },
];

/** The unit a box next to it takes (SYSTEM > Settings). */
const U = ({ q }: { q: Quantity }) => <span className="adsb-unit">{unit(q).label}</span>;

function Icon({ s, category, color }: { s: AdsbSettings; category: AdsbCategory; color: string }) {
  const { svg, turns } = adsbIconSvg(s.icon, category, color, Math.round(ICON_PX * s.size));
  // Shown turned a little, as on the map (an aircraft heading 45°).
  return <span className="adsb-preview-icon" style={{ transform: turns ? "rotate(45deg)" : undefined }} dangerouslySetInnerHTML={{ __html: svg }} />;
}

export function AdsbEditor() {
  const s = useAdsb();
  useUnits(); // re-render when a unit changes
  const traffic = useThrottledStore(trafficStore, 1000);
  const vehicle = useThrottledStore(vehicleStore, 1000);
  const counts = countByGroup(traffic);
  const shownNow = s.show ? filterTraffic(traffic, vehicle, s).length : 0;
  const isDefault = JSON.stringify(s) === JSON.stringify(DEFAULT_ADSB);
  const noPosition = !vehicle?.hasPosition;

  return (
    <div className="layout-page adsb-editor">
      <div className="layout-page-head">
        <h2>ADS-B traffic</h2>
        <button
          className={s.show ? "active" : ""}
          aria-pressed={s.show}
          onClick={() => setAdsb({ show: !s.show })}
          title="Show or hide ADS-B aircraft on every Flight Map"
        >
          <span className="size-stack">
            <span className={s.show ? "" : "size-hidden"}>✓ Display on Flight Map</span>
            <span className={s.show ? "size-hidden" : ""} aria-hidden={s.show}>✗ Display on Flight Map</span>
          </span>
        </button>
        <button onClick={resetAdsb} disabled={isDefault} title="Every choice on this page back to its default">
          All to defaults
        </button>
      </div>
      <p className="muted small layout-page-intro">
        Aircraft heard by the vehicle's ADS-B receiver (ArduPilot: ADSB_TYPE set, sent at the SRn_ADSB rate), drawn on
        the Flight Map and turned to their heading. Hover over one for its details.{" "}
        <b>
          {traffic.length === 0
            ? "No aircraft heard now."
            : `${traffic.length} aircraft heard now, ${shownNow} shown with these choices.`}
        </b>
      </p>

      <div className="adsb-sections">
        <fieldset className="adsb-section" disabled={!s.show}>
          <legend>Icons</legend>
          <label className="adsb-row">
            <span className="adsb-key">Icon</span>
            <select value={s.icon} onChange={(e) => setAdsb({ icon: e.target.value as AdsbIconStyle })}>
              {ICON_STYLES.map((i) => <option key={i.id} value={i.id}>{i.label}</option>)}
            </select>
          </label>
          <label className="adsb-row" title="1 = about the size of the vehicle's own icon">
            <span className="adsb-key">Size</span>
            <input
              type="range" min={SIZE_RANGE.min} max={SIZE_RANGE.max} step={SIZE_RANGE.step} value={s.size}
              onChange={(e) => setAdsb({ size: Number(e.target.value) })}
            />
            <span className="num adsb-size">{s.size.toFixed(1)}×</span>
          </label>
          <label className="adsb-row">
            <span className="adsb-key">Color</span>
            <input type="color" value={s.color} onChange={(e) => setAdsb({ color: e.target.value })} />
          </label>
          <label className="adsb-row">
            <span className="adsb-key">Label</span>
            <select value={s.label} onChange={(e) => setAdsb({ label: e.target.value as AdsbLabel })}>
              {LABELS.map((l) => <option key={l.id} value={l.id}>{l.label}</option>)}
            </select>
          </label>
          <div className="adsb-preview" aria-label="Preview">
            {PREVIEW.map((p) => (
              <span key={p.category} className="adsb-preview-item">
                <Icon s={s} category={p.category} color={s.color} />
                <span className="small muted">{p.label}</span>
              </span>
            ))}
            <span className="adsb-preview-item">
              <Icon s={s} category="light" color={s.alertColor} />
              <span className="small muted">Alert</span>
            </span>
          </div>
        </fieldset>

        <fieldset className="adsb-section" disabled={!s.show}>
          <legend>Alerts</legend>
          <p className="muted small adsb-note">
            Drawn in the alert color: aircraft within both distances of the selected vehicle, and any aircraft squawking
            7500, 7600 or 7700.
          </p>
          <label className="adsb-row">
            <span className="adsb-key">Alert color</span>
            <input type="color" value={s.alertColor} onChange={(e) => setAdsb({ alertColor: e.target.value })} />
          </label>
          <label className="adsb-row">
            <span className="adsb-key">Closer than</span>
            <UnitInput q="dist" value={s.alertDist} decimals={2} onChange={(v) => setAdsb({ alertDist: Math.max(0, v ?? 0) })} />
            <U q="dist" />
            <span className="muted small">horizontally</span>
          </label>
          <label className="adsb-row">
            <span className="adsb-key">and within ±</span>
            <UnitInput q="alt" value={s.alertHeight} decimals={0} onChange={(v) => setAdsb({ alertHeight: Math.max(0, v ?? 0) })} />
            <U q="alt" />
            <span className="muted small">of its altitude</span>
          </label>
        </fieldset>

        <fieldset className="adsb-section" disabled={!s.show}>
          <legend>Which aircraft</legend>
          {noPosition && (s.maxRange !== null || s.altFilter === "relative") && (
            <p className="small adsb-warn">The selected vehicle has no position: distance and relative altitude don't filter until it has.</p>
          )}
          <label className="adsb-row" title="Measured from the selected vehicle">
            <input type="checkbox" checked={s.maxRange !== null} onChange={(e) => setAdsb({ maxRange: e.target.checked ? 18520 : null })} />
            <span className="adsb-key">Only within</span>
            <UnitInput
              q="dist" value={s.maxRange} decimals={2} disabled={!s.show || s.maxRange === null} placeholder="off"
              onChange={(v) => setAdsb({ maxRange: v !== null && v > 0 ? v : null })}
            />
            <U q="dist" />
            <span className="muted small">of the vehicle</span>
          </label>

          <div className="adsb-row adsb-alt" role="radiogroup" aria-label="Altitude">
            <span className="adsb-key">Altitude</span>
            {(
              [
                ["any", "Any"],
                ["band", "Between"],
                ["relative", "Within ± of the vehicle"],
              ] as [AdsbAltFilter, string][]
            ).map(([id, label]) => (
              <label key={id}>
                <input type="radio" name="adsb-alt" checked={s.altFilter === id} onChange={() => setAdsb({ altFilter: id })} /> {label}
              </label>
            ))}
          </div>
          {s.altFilter === "band" && (
            <label className="adsb-row adsb-sub">
              <UnitInput q="alt" value={s.altMin} decimals={0} onChange={(v) => setAdsb({ altMin: v ?? 0 })} />
              <U q="alt" />
              <span>and</span>
              <UnitInput q="alt" value={s.altMax} decimals={0} onChange={(v) => setAdsb({ altMax: v ?? DEFAULT_ADSB.altMax })} />
              <U q="alt" />
              <span className="muted small">above sea level</span>
              {s.altMin > s.altMax && <span className="small adsb-warn">the lower one is higher: nothing is shown</span>}
            </label>
          )}
          {s.altFilter === "relative" && (
            <label className="adsb-row adsb-sub">
              <span>±</span>
              <UnitInput q="alt" value={s.altRel} decimals={0} onChange={(v) => setAdsb({ altRel: Math.max(0, v ?? 0) })} />
              <U q="alt" />
              <span className="muted small">of the selected vehicle's altitude</span>
            </label>
          )}
          <p className="muted small adsb-note">Aircraft that don't report an altitude are always shown.</p>

          <div className="adsb-types">
            <span className="adsb-key">Types</span>
            <div className="adsb-type-list">
              {ADSB_GROUPS.map((g) => (
                <label key={g.id} title={g.hint}>
                  <input
                    type="checkbox" checked={s.groups[g.id] !== false}
                    onChange={(e) => setAdsb({ groups: { ...s.groups, [g.id]: e.target.checked } })}
                  />{" "}
                  {g.label}
                  {counts.get(g.id) ? <span className="muted small"> ({counts.get(g.id)} now)</span> : null}
                </label>
              ))}
            </div>
          </div>

          <label className="adsb-row" title="A receiver stops reporting an aircraft it no longer hears; it is drawn faded after 10 s">
            <span className="adsb-key">Hide after</span>
            <select value={s.hideAfter} onChange={(e) => setAdsb({ hideAfter: Number(e.target.value) })}>
              {HIDE_AFTER_CHOICES.map((n) => <option key={n} value={n}>{n} s</option>)}
            </select>
            <span className="muted small">not heard</span>
          </label>
        </fieldset>
      </div>
    </div>
  );
}
