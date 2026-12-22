// RTK / GPS Inject's settings: caster addresses as they are pasted, what Rust connects to, and old
// or partial saves filled from the defaults.
import { describe, expect, it } from "vitest";
import { RTK_DEFAULT, parseNtripUrl, toConnect, withDefaults } from "./rtk";

describe("parseNtripUrl", () => {
  it("reads the forms casters are given in", () => {
    // ardupilot.org's form.
    expect(parseNtripUrl("http://me:secret@caster.example.com:2102/P807_RTCM")).toEqual({
      caster: { host: "caster.example.com", port: 2102, username: "me", password: "secret" },
      mountpoint: "P807_RTCM",
    });
    expect(parseNtripUrl("ntrip://rtk2go.example:2101/MOUNT")?.caster.username).toBe("");
    // No scheme, no port: NTRIP's usual 2101.
    expect(parseNtripUrl("caster.example/M")).toEqual({ caster: { host: "caster.example", port: 2101, username: "", password: "" }, mountpoint: "M" });
    // An e-mail address as the user name, escaped.
    expect(parseNtripUrl("http://a%40b.com:p%3Aw@h:2101/M")?.caster).toMatchObject({ username: "a@b.com", password: "p:w" });
    expect(parseNtripUrl("http://[::1]:2101/M")?.caster.host).toBe("::1");
    expect(parseNtripUrl("caster.example")?.mountpoint).toBe("");
  });

  it("refuses what isn't an address", () => {
    expect(parseNtripUrl("")).toBeNull();
    expect(parseNtripUrl("two words")).toBeNull();
    expect(parseNtripUrl("host:99999/M")).toBeNull();
  });

  it("refuses https: no TLS, so the password would go in the clear", () => {
    expect(parseNtripUrl("https://me:secret@caster.example:443/M")).toBeNull();
    expect(parseNtripUrl("HTTPS://caster.example/M")).toBeNull();
  });
});

describe("toConnect", () => {
  it("sends only the chosen source, trimmed; u-blox setup only for a serial base", () => {
    const s = withDefaults({
      ...RTK_DEFAULT,
      kind: "ntrip",
      ntrip: { caster: { host: " c.example ", port: 2101, username: "u", password: "p" }, mountpoint: " M ", sendPosition: true },
    });
    expect(toConnect(s)).toEqual({
      source: { kind: "ntrip", caster: { host: "c.example", port: 2101, username: "u", password: "p" }, mountpoint: "M", sendPosition: true },
      ubloxSetup: false,
      surveyIn: { accuracyM: 2, durationS: 60 },
    });
    expect(toConnect({ ...s, kind: "serial", serial: { port: "COM7", baud: 38400 } })).toMatchObject({
      source: { kind: "serial", port: "COM7", baud: 38400 },
      ubloxSetup: true,
    });
    expect(toConnect({ ...s, kind: "udp" }).source).toEqual({ kind: "udp", port: 2102, localOnly: false });
  });

  it("fills a partial save from the defaults", () => {
    const s = withDefaults({ kind: "tcp", ntrip: { mountpoint: "X" } } as never);
    expect(s.kind).toBe("tcp");
    expect(s.ntrip.mountpoint).toBe("X");
    expect(s.ntrip.caster.port).toBe(2101);
    expect(s.surveyIn).toEqual({ accuracyM: 2, durationS: 60 });
    expect(withDefaults({ kind: "bogus" } as never).kind).toBe("serial");
  });
});
