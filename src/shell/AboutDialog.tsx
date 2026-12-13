// About MCS (⚙ menu > About MCS…): version (app version + the git commit the build was made from,
// stamped by vite.config.ts), the GitHub repository, the source of the bundled SITL simulators
// (ArduPilot commit; Cygwin source packages on this version's GitHub Release, or the rolling
// `nightly` one for a nightly build, as in scripts/fetch-sitl.mjs; RELEASING.md), and
// its authors. Links open in the system browser. Closes on the backdrop, Close or Escape.
import { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { openExternal } from "../core/externalLinks";

export const REPO_URL = "https://github.com/Mat-Map-Lab/MCS";
const AUTHORS = ["f16v1per", "Mike111177"];

function Link({ href, children }: { href: string; children: React.ReactNode }) {
  return (
    <a
      href={href}
      onClick={(e) => {
        e.preventDefault();
        openExternal(href, e.currentTarget.ownerDocument).catch(() => {});
      }}
      title={href}
    >
      {children}
    </a>
  );
}

export function AboutDialog({ onClose }: { onClose: () => void }) {
  const [version, setVersion] = useState<string | null>(null);
  useEffect(() => {
    getVersion().then(setVersion, () => setVersion(null));
  }, []);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);
  const commit = __MCS_COMMIT__;
  const short = commit.slice(0, 7);

  return (
    <div className="modal-backdrop" onMouseDown={onClose}>
      <div className="modal about-dialog" role="dialog" aria-label="About MCS" onMouseDown={(e) => e.stopPropagation()}>
      <h2>MCS - Mission Control System</h2>
      <p className="muted">Ground control station for ArduPilot and PX4 vehicles.</p>
      <table className="about-table">
        <tbody>
          <tr>
            <th>Version</th>
            <td>
              {version ?? "?"}
              {commit ? (
                <>
                  {" "}
                  · commit <Link href={`${REPO_URL}/commit/${commit}`}><code>{short}</code></Link>
                  {__MCS_COMMIT_DATE__ && <span className="muted"> ({__MCS_COMMIT_DATE__})</span>}
                  {__MCS_DIRTY__ && <span className="muted" title="Built with changes that weren't committed yet"> + local changes</span>}
                </>
              ) : (
                <span className="muted"> · commit unknown</span>
              )}
            </td>
          </tr>
          <tr>
            <th>GitHub</th>
            <td>
              <Link href={REPO_URL}>{REPO_URL.replace("https://", "")}</Link>
            </td>
          </tr>
          {__MCS_SITL_COMMITS__.length > 0 && (
            <tr>
              <th>Bundled simulators</th>
              <td>
                ArduPilot source:{" "}
                {__MCS_SITL_COMMITS__.map((c, i) => (
                  <span key={c}>
                    {i > 0 && ", "}
                    <Link href={`https://github.com/ArduPilot/ardupilot/tree/${c}`}>
                      commit <code>{c.slice(0, 8)}</code>
                    </Link>
                  </span>
                ))}
                <br />
                Cygwin runtime source:{" "}
                {version?.includes("-nightly.") ? (
                  <Link href={`${REPO_URL}/releases/tag/nightly`}>MCS nightly release</Link>
                ) : version ? (
                  <Link href={`${REPO_URL}/releases/tag/v${version}`}>MCS v{version} release</Link>
                ) : (
                  "MCS release page"
                )}
                <div className="muted">Licenses: sitl\NOTICE.txt in the program folder</div>
              </td>
            </tr>
          )}
          <tr>
            <th>Created by</th>
            <td>
              {AUTHORS.map((a, i) => (
                <span key={a}>
                  {i > 0 && " and "}
                  <Link href={`https://github.com/${a}`}>{a}</Link>
                </span>
              ))}
            </td>
          </tr>
        </tbody>
      </table>
      <div className="about-buttons">
        <button onClick={onClose} autoFocus>Close</button>
      </div>
      </div>
    </div>
  );
}
