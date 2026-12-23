// A video stream as the HUD's background (hud/hudBackground.ts), the HUD drawn over the picture as
// Mission Planner does (https://ardupilot.org/planner/docs/mission-planner-flight-data.html, the HUD's
// Video menu). Without a picture the HUD draws its own horizon, and a note says why: the attitude is
// always in view.
import { useRef } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { HudCanvas, type HudCanvasProps } from "../hud/HudCanvas";
import { usePanelSetting } from "../instances";
import { type VideoStream, streamName } from "./source";
import { usePlayer } from "./usePlayer";
import { statusText } from "./VideoPanel";
import "./video.css";

/** Each HUD's: the picture fills it, its edges cut off; else the whole picture shows. */
export const HUD_VIDEO_CROP_KEY = "hud.videoCrop";

export function HudVideo({ stream, hud }: { stream: VideoStream; hud: HudCanvasProps }) {
  const root = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const video = useRef<HTMLVideoElement>(null);
  const { state, retry } = usePlayer(stream, root, canvas, video);
  const surface = state.phase === "playing" ? state.surface : null;
  const name = streamName(stream);
  const [crop, setCrop] = usePanelSetting<boolean>(HUD_VIDEO_CROP_KEY, true);
  return (
    <div className={crop ? "hud-video crop" : "hud-video"} ref={root}>
      <canvas ref={canvas} hidden={surface !== "canvas"} role="img" aria-label={t`Video from ${name}`} />
      <video ref={video} className={surface === "video" || surface === "file" ? "" : "waiting"} muted playsInline aria-label={t`Video from ${name}`} />
      <HudCanvas {...hud} overlay noScene={() => !surface} redrawKey={surface} />
      {/* Where Synthetic Vision has its Layers button, and looking the same. */}
      <div className="map-top-left">
        <div className="map-tools map-tools-mini" role="toolbar" aria-label={t`Video tools`}>
          <button
            type="button"
            className={crop ? "map-tool active" : "map-tool"}
            aria-pressed={crop}
            aria-label={t`Crop to fill`}
            title={t`Crop to fill: the video fills the HUD, its edges cut off. Off: the whole picture.`}
            onClick={() => setCrop(!crop)}
          >
            <span className="map-tool-icon">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
                <path d="M6 2v14a2 2 0 0 0 2 2h14M2 6h14a2 2 0 0 1 2 2v14" />
              </svg>
            </span>
          </button>
        </div>
      </div>
      {!surface && (
        <div className="hud-video-note" role="status">
          <span title={state.phase === "ended" ? state.end.message : undefined}>
            {name}: {statusText(state)}
          </span>
          {state.phase === "ended" && !state.again && (
            <button onClick={retry}>
              <Trans>Try again now</Trans>
            </button>
          )}
        </div>
      )}
    </div>
  );
}
