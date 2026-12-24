// "Video" panel (Flight column of the add-panel menu): shows one of the user's video streams (an RTSP
// camera, a web stream, a capture device: source.ts), each copy its own. Without a stream in the list
// it shows the form for the first one; else the picture with a bar over it to pick another or edit it.
import { useRef, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { usePanelSetting } from "../instances";
import { SourceForm } from "./SourceForm";
import { VIDEO_PANEL_DEFAULT, VIDEO_PANEL_KEY, type VideoPanelSettings, type VideoStream, newStream, streamName, useVideoStreams } from "./source";
import { type PlayState, usePlayer } from "./usePlayer";
import "./video.css";

export function statusText(s: PlayState): string {
  if (s.phase === "off") return t({ message: "Stopped", context: "video" });
  if (s.phase === "connecting") return t`Connecting…`;
  if (s.phase === "playing") return t({ message: "Live", context: "video" });
  return s.again ? t`No video: trying again` : t`No video`;
}

/** The picker's last entry. */
const ADD = "+";

export function VideoPanel() {
  const [{ stream: chosen, on }, save] = usePanelSetting<VideoPanelSettings>(VIDEO_PANEL_KEY, VIDEO_PANEL_DEFAULT);
  const streams = useVideoStreams();
  const stream = streams.find((s) => s.id === chosen) ?? null;
  /** The stream in the form. */
  const [editing, setEditing] = useState<VideoStream | null>(null);
  const [first] = useState(newStream);
  const root = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const video = useRef<HTMLVideoElement>(null);
  const { state, retry } = usePlayer(on ? stream : null, root, canvas, video);

  const form = editing ?? (streams.length ? null : first);
  const surface = state.phase === "playing" ? state.surface : null;
  const name = stream ? streamName(stream) : "";
  const recorded = surface === "file";
  return (
    <div className="video-panel" ref={root}>
      <div className={`video-stage ${surface ? "" : "idle"}`} hidden={!!form}>
        <canvas ref={canvas} hidden={surface !== "canvas"} role="img" aria-label={t`Video from ${name}`} />
        {/* Kept laid out while it loads: only its picture is hidden. */}
        <video
          ref={video}
          className={surface === "video" || recorded ? "" : "waiting"}
          controls={recorded}
          muted
          playsInline
          aria-label={t`Video from ${name}`}
        />
        {!surface && (
          <div className="video-message" role="status">
            {stream ? <b>{statusText(state)}</b> : <Trans>Choose a stream above.</Trans>}
            {state.phase === "ended" && <span>{state.end.message}</span>}
            {state.phase === "ended" && (
              <button onClick={retry}>
                <Trans>Try again now</Trans>
              </button>
            )}
            {stream && !on && (
              <button className="primary" onClick={() => save({ stream: stream.id, on: true })}>
                <Trans comment="start showing the video">Watch</Trans>
              </button>
            )}
          </div>
        )}
        <div className="video-bar">
          <select
            className="video-name"
            aria-label={t`Video stream`}
            value={stream?.id ?? ""}
            onChange={(e) => {
              if (e.target.value === ADD) setEditing(newStream());
              else save({ stream: e.target.value, on: true });
            }}
          >
            {!stream && (
              <option value="" disabled>
                {t`Choose a stream`}
              </option>
            )}
            {streams.map((s) => (
              <option key={s.id} value={s.id}>
                {streamName(s)}
              </option>
            ))}
            <option value={ADD}>{t`Add a stream…`}</option>
          </select>
          {stream && on && (
            <button onClick={() => save({ stream: stream.id, on: false })}>
              <Trans comment="stop showing the video">Stop</Trans>
            </button>
          )}
          {stream && (
            <button onClick={() => setEditing(stream)}>
              <Trans>Edit</Trans>
            </button>
          )}
        </div>
      </div>
      {form && (
        <SourceForm
          key={form.id}
          stream={form}
          saved={streams.some((s) => s.id === form.id)}
          submitLabel={t({ message: "Watch", comment: "start showing the video" })}
          onCancel={streams.length ? () => setEditing(null) : undefined}
          // The first stream's form too, once begun: another panel may save a stream meanwhile.
          onEdit={() => setEditing(form)}
          onDeleted={() => setEditing(null)}
          onSaved={(s) => {
            save({ stream: s.id, on: true });
            setEditing(null);
            // The same source again: the user wants it tried now.
            retry();
          }}
        />
      )}
    </div>
  );
}
