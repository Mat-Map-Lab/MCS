// SETTINGS > Video streams: the user's cameras, web streams and capture devices (panels/video/source.ts),
// set up once and picked by name in the Video panels and as a HUD's background (its tab settings).
import { useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { SourceForm, videoKinds } from "../panels/video/SourceForm";
import { type VideoStream, newStream, sourceName, streamName, useVideoStreams } from "../panels/video/source";
import "./system.css";

export function VideoStreams() {
  const streams = useVideoStreams();
  const [editing, setEditing] = useState<VideoStream | null>(null);
  const close = () => setEditing(null);
  const kinds = new Map(videoKinds().map((k) => [k.id, k.label]));
  return (
    <div className="system-settings">
      <h2>
        <Trans>Video streams</Trans>
      </h2>
      <p className="muted">
        <Trans>Set a camera up once, then pick it by name: in a Video panel, or behind the HUD (right-click the HUD's tab).</Trans>
      </p>
      {streams.length > 0 && (
        <table className="relay-clients video-streams">
          <thead>
            <tr>
              <th>
                <Trans context="a video stream's name">Name</Trans>
              </th>
              <th>
                <Trans>Kind of source</Trans>
              </th>
              <th>
                <Trans context="where a video stream comes from">Source</Trans>
              </th>
              <th />
            </tr>
          </thead>
          <tbody>
            {streams.map((s) => {
              const name = streamName(s);
              return (
                <tr key={s.id} className={editing?.id === s.id ? "active" : ""}>
                  <td>{name}</td>
                  <td>{kinds.get(s.kind)}</td>
                  <td>
                    <span className="ltr">{sourceName(s)}</span>
                  </td>
                  <td>
                    <button aria-label={t`Edit ${name}`} onClick={() => setEditing(s)}>
                      <Trans>Edit</Trans>
                    </button>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
      {editing ? (
        <SourceForm
          key={editing.id}
          stream={editing}
          saved={streams.some((s) => s.id === editing.id)}
          submitLabel={t`Save`}
          onSaved={close}
          onDeleted={close}
          onCancel={close}
        />
      ) : (
        <p>
          <button onClick={() => setEditing(newStream())}>
            <Trans>Add a stream</Trans>
          </button>
        </p>
      )}
    </div>
  );
}
