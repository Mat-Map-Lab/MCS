// The Video panel's source form. Nothing is saved until Watch is pressed.
import { type FormEvent, useCallback, useEffect, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import type { RtspTransport, WebStreamKind } from "../../core/types";
import { type VideoKind, type VideoSettings, hasSource } from "./source";

const kinds = (): { id: VideoKind; label: string }[] => [
  { id: "rtsp", label: t`RTSP camera` },
  { id: "web", label: t`Web stream` },
  { id: "device", label: t`Capture device` },
];

const webKinds = (): { id: WebStreamKind; label: string }[] => [
  { id: "hls", label: "HLS (.m3u8)" },
  { id: "mjpeg", label: "MJPEG" },
  { id: "webrtc", label: "WebRTC (WHEP)" },
  { id: "file", label: t`Video file (MP4, WebM)` },
];

interface Props {
  settings: VideoSettings;
  onWatch: (s: VideoSettings) => void;
  onCancel?: () => void;
}

export function SourceForm({ settings, onWatch, onCancel }: Props) {
  const [draft, setDraft] = useState(settings);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (hasSource(draft)) onWatch(draft);
  };
  return (
    <form className="video-form" onSubmit={submit}>
      <div className="mode-switch" role="group" aria-label={t`Kind of source`}>
        {kinds().map((k) => (
          <button
            key={k.id}
            type="button"
            className={draft.kind === k.id ? "active" : ""}
            aria-pressed={draft.kind === k.id}
            onClick={() => setDraft({ ...draft, kind: k.id })}
          >
            {k.label}
          </button>
        ))}
      </div>
      {draft.kind === "device" ? <DeviceField draft={draft} onChange={setDraft} /> : <AddressFields kind={draft.kind} draft={draft} onChange={setDraft} />}
      <div className="video-form-buttons">
        <button type="submit" className="primary" disabled={!hasSource(draft)}>
          <Trans comment="start showing the video">Watch</Trans>
        </button>
        {onCancel && (
          <button type="button" onClick={onCancel}>
            <Trans>Cancel</Trans>
          </button>
        )}
      </div>
    </form>
  );
}

interface FieldsProps {
  draft: VideoSettings;
  onChange: (s: VideoSettings) => void;
}

function AddressFields({ kind, draft, onChange }: FieldsProps & { kind: "rtsp" | "web" }) {
  const set = (over: Partial<VideoSettings["rtsp"] & VideoSettings["web"]>) => onChange({ ...draft, [kind]: { ...draft[kind], ...over } });
  const { url, username, password } = draft[kind];
  return (
    <>
      <label>
        <Trans>Address</Trans>
        <input
          className="ltr"
          value={url}
          spellCheck={false}
          placeholder={kind === "rtsp" ? "rtsp://192.168.144.25:8554/main.264" : "http://192.168.1.10:8889/camera/whep"}
          onChange={(e) => set({ url: e.target.value })}
        />
      </label>
      {kind === "rtsp" ? (
        <label>
          <Trans>Transport</Trans>
          <select value={draft.rtsp.transport} onChange={(e) => set({ transport: e.target.value as RtspTransport })}>
            <option value="tcp">TCP</option>
            <option value="udp">UDP</option>
          </select>
        </label>
      ) : (
        <label>
          <Trans>Kind of stream</Trans>
          <select value={draft.web.stream ?? ""} onChange={(e) => set({ stream: (e.target.value || null) as WebStreamKind | null })}>
            <option value="">{t`Find out from the address`}</option>
            {webKinds().map((k) => (
              <option key={k.id} value={k.id}>
                {k.label}
              </option>
            ))}
          </select>
        </label>
      )}
      <div className="video-login">
        <label>
          <Trans>User name (if needed)</Trans>
          <input className="ltr" value={username} autoComplete="off" spellCheck={false} onChange={(e) => set({ username: e.target.value })} />
        </label>
        <label>
          <Trans>Password</Trans>
          <input className="ltr" type="password" value={password} autoComplete="off" onChange={(e) => set({ password: e.target.value })} />
        </label>
      </div>
    </>
  );
}

function DeviceField({ draft, onChange }: FieldsProps) {
  // null: not asked yet. Until the user allows the camera, devices are listed without a name or id.
  const [devices, setDevices] = useState<MediaDeviceInfo[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const media = navigator.mediaDevices as MediaDevices | undefined;

  const list = useCallback(async () => {
    if (!media) return;
    setDevices((await media.enumerateDevices()).filter((d) => d.kind === "videoinput"));
  }, [media]);
  useEffect(() => {
    if (!media) return;
    const refresh = () => void list().catch((e) => setProblem(String(e)));
    refresh();
    media.addEventListener("devicechange", refresh);
    return () => media.removeEventListener("devicechange", refresh);
  }, [media, list]);

  const allow = async () => {
    setProblem(null);
    try {
      const stream = await media!.getUserMedia({ video: true });
      stream.getTracks().forEach((track) => track.stop());
      await list();
    } catch (e) {
      const denied = e instanceof DOMException && e.name === "NotAllowedError";
      setProblem(
        denied
          ? t`MCS may not use the camera. Allow it in this computer's privacy settings, then try again.`
          : t`The device can't be opened: another program may be using it.`,
      );
    }
  };

  if (!media) {
    return (
      <p className="muted">
        <Trans>Capture devices aren't available on this computer.</Trans>
      </p>
    );
  }
  const named = devices?.filter((d) => d.deviceId) ?? [];
  const { id, label } = draft.device;
  const unplugged = id !== "" && !named.some((d) => d.deviceId === id);
  const hidden = devices !== null && devices.length > 0 && named.length === 0;
  return (
    <>
      <label>
        <Trans>Device</Trans>
        <select
          value={id}
          onChange={(e) => {
            const d = named.find((n) => n.deviceId === e.target.value);
            if (d) onChange({ ...draft, device: { id: d.deviceId, label: d.label } });
          }}
        >
          <option value="" disabled>
            {t`Choose a device`}
          </option>
          {unplugged && <option value={id}>{t`${label} (not connected)`}</option>}
          {named.map((d) => (
            <option key={d.deviceId} value={d.deviceId}>
              {d.label}
            </option>
          ))}
        </select>
      </label>
      {hidden && (
        <button type="button" onClick={() => void allow()}>
          <Trans>Allow the camera to list devices</Trans>
        </button>
      )}
      {devices?.length === 0 && (
        <p className="muted small">
          <Trans>No capture device found. Plug one in: it is listed as soon as this computer knows it.</Trans>
        </p>
      )}
      {problem && <p className="warn-text small">{problem}</p>}
    </>
  );
}
