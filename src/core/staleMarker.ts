// The stale-telemetry readiness marker, for scripts and the end-to-end tests (e2e/README.md):
// `data-stale` on a readout while it shows no live data (no vehicle, or no heartbeat). Set on the
// element directly from the store, so the readout itself never renders again for it.
import { type RefObject, useEffect } from "react";
import type { VehicleState } from "./types";
import { vehicleStore } from "./telemetry";

/** No live data: no vehicle, or its heartbeats stopped. */
export const isStale = (v: VehicleState | null) => !v || !v.connected;

export function useStaleMarker(ref: RefObject<HTMLElement | null>) {
  useEffect(() => {
    const apply = () => ref.current?.toggleAttribute("data-stale", isStale(vehicleStore.get()));
    apply();
    return vehicleStore.subscribe(apply);
  }, [ref]);
}
