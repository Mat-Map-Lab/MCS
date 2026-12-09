import { describe, expect, it } from "vitest";
import { REALFLIGHT_ARGS, realFlightHost, withRealFlight } from "./simOptions";

describe("RealFlight extra arguments", () => {
  it("finds RealFlight's address in the model argument (the last one wins, as in SITL)", () => {
    expect(realFlightHost("")).toBeNull();
    expect(realFlightHost("--serial1 udpclient:127.0.0.1:14560")).toBeNull();
    expect(realFlightHost(REALFLIGHT_ARGS)).toBe("127.0.0.1");
    expect(realFlightHost("--model flightaxis:192.168.1.20")).toBe("192.168.1.20");
    expect(realFlightHost("--model=flightaxis")).toBe("127.0.0.1");
    expect(realFlightHost("-Mflightaxis:10.0.0.5 -s1")).toBe("10.0.0.5");
    expect(realFlightHost("--model flightaxis:10.0.0.5 -M plane-jet")).toBeNull();
  });

  it("adds RealFlight in place of another model and keeps the other arguments", () => {
    expect(withRealFlight("")).toBe(REALFLIGHT_ARGS);
    expect(withRealFlight("--serial1 udpclient:127.0.0.1:14560")).toBe(`--serial1 udpclient:127.0.0.1:14560 ${REALFLIGHT_ARGS}`);
    expect(withRealFlight("-M plane-jet --wipe")).toBe(`--wipe ${REALFLIGHT_ARGS}`);
    expect(withRealFlight("-Mplane-3d")).toBe(REALFLIGHT_ARGS);
  });

  it("keeps an address the user typed", () => {
    expect(withRealFlight("--model flightaxis:192.168.1.20")).toBe("--model flightaxis:192.168.1.20");
  });
});
