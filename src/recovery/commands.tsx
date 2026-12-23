// The recovery page's two vehicle commands, RTL and Disarm: never Arm (user requirement), nor a
// forced Disarm.
import { t } from "@lingui/core/macro";
import { api } from "../core/api";
import { logMessage } from "../core/telemetry";
import type { VehicleState } from "../core/types";
import { ConfirmButton } from "../shell/ConfirmButton";
import { toast } from "../shell/toast";

interface CommandProps {
  v: VehicleState;
  several: boolean;
  playback: boolean;
}

/** Sends a command and says so in the messages, or why it failed (`what`: the button's name). */
async function send(sysid: number, what: string, command: Promise<void>) {
  try {
    await command;
    logMessage(t`Sent: ${what}`, 6, sysid);
  } catch (e) {
    const error = String(e);
    logMessage(t`${what} failed: ${error}`, 3, sysid);
    toast(t`${what} failed: ${error}`);
  }
}

// Both ask as set for the Actions tab's buttons on SETTINGS > Confirmations. With several vehicles
// they name theirs: this page starts on the first one, not the one MCS had selected. The key: another
// vehicle picked while a button asks, so it asks again.

export function RtlButton({ v, several, playback }: CommandProps) {
  const sysid = v.sysid;
  return (
    <ConfirmButton
      key={sysid}
      className="big"
      confirmId="rtl"
      armed={v.armed}
      disabled={playback}
      label={several ? t`RTL vehicle ${sysid}` : "RTL"}
      confirmLabel={several ? t`Confirm RTL vehicle ${sysid}?` : t`Confirm RTL?`}
      onConfirm={() => void send(sysid, "RTL", api.rtl(sysid))}
    />
  );
}

/** Grayed out once disarmed: it never turns into Arm, as the Actions tab's does. Not forced, so the
 *  autopilot can refuse it in flight. */
export function DisarmButton({ v, several, playback }: CommandProps) {
  const sysid = v.sysid;
  const noRearm = t`You cannot re-arm from this page.`;
  const disarm = t({ message: "Disarm", context: "button: disarm the vehicle" });
  return (
    <ConfirmButton
      key={sysid}
      className="big"
      confirmId="disarm"
      armed={v.armed}
      disabled={playback || !v.armed}
      label={several ? t`Disarm vehicle ${sysid}` : disarm}
      confirmLabel={`${several ? t`Confirm disarm vehicle ${sysid}?` : t`Confirm disarm?`}\n${noRearm}`}
      title={noRearm}
      onConfirm={() => void send(sysid, disarm, api.arm(sysid, false))}
    />
  );
}
