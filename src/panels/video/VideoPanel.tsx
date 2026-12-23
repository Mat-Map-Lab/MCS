// "Video" panel (Flight column of the add-panel menu): watches an RTSP camera, a web stream (HLS,
// MJPEG, WebRTC, a video file) or a capture device (a webcam, an HDMI / analog grabber). Each copy
// has its own source. Without one it shows the source form, else the picture with a bar over it.
import { useRef, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { usePanelSetting } from "../instances";
import { SourceForm } from "./SourceForm";
import { VIDEO_SOURCE_KEY, VIDEO_DEFAULT, type VideoSettings, hasSource, sourceName, withDefaults } from "./source";
import { type PlayState, usePlayer } from "./usePlayer";
import "./video.css";

function statusText(s: PlayState): string {
  if (s.phase === "off") return t({ message: "Stopped", context: "video" });
  if (s.phase === "connecting") return t`Connecting…`;
  if (s.phase === "playing") return t({ message: "Live", context: "video" });
  return s.again ? t`No video: trying again` : t`No video`;
}

export function VideoPanel() {
  const [saved, save] = usePanelSetting<VideoSettings>(VIDEO_SOURCE_KEY, VIDEO_DEFAULT);
  const settings = withDefaults(saved);
  const [editing, setEditing] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const video = useRef<HTMLVideoElement>(null);
  const ready = hasSource(settings);
  const { state, retry } = usePlayer(ready && settings.on ? settings : null, root, canvas, video);

  const form = editing || !ready;
  const surface = state.phase === "playing" ? state.surface : null;
  const name = sourceName(settings);
  const recorded = surface === "file";
  return (
    <div className="video-panel" ref={root}>
      <div className={`video-stage ${surface ? "" : "idle"}`} hidden={form}>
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
            <b>{statusText(state)}</b>
            {state.phase === "ended" && <span>{state.end.message}</span>}
            {state.phase === "ended" && (
              <button onClick={retry}>
                <Trans>Try again now</Trans>
              </button>
            )}
            {state.phase === "off" && !settings.on && (
              <button className="primary" onClick={() => save({ ...settings, on: true })}>
                <Trans comment="start showing the video">Watch</Trans>
              </button>
            )}
          </div>
        )}
        <div className="video-bar">
          <span className="video-name ltr" title={name}>
            {name}
          </span>
          {settings.on && (
            <button onClick={() => save({ ...settings, on: false })}>
              <Trans comment="stop showing the video">Stop</Trans>
            </button>
          )}
          <button onClick={() => setEditing(true)}>
            <Trans>Change source</Trans>
          </button>
        </div>
      </div>
      {form && (
        <SourceForm
          settings={settings}
          onCancel={ready ? () => setEditing(false) : undefined}
          onWatch={(s) => {
            save({ ...s, on: true });
            setEditing(false);
            // The same source again: the user wants it tried now.
            retry();
          }}
        />
      )}
    </div>
  );
}
