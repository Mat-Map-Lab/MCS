// About MCS (⚙ menu > About MCS…): version (app version + the git commit the build was made from,
// stamped by vite.config.ts), the GitHub repository, the source of the bundled SITL simulators
// (ArduPilot commit; Cygwin source packages on this version's GitHub Release, or the rolling
// `nightly` one for a nightly build, as in scripts/fetch-sitl.mjs; RELEASING.md), and
// its authors. Links open in the system browser. Closes on the backdrop, Close or Escape.
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { openExternal } from "../core/externalLinks";

export const REPO_URL = "https://github.com/Mat-Map-Lab/MCS";
const AUTHORS = ["f16v1per", "Mike111177"] as const;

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
  const [first, second] = AUTHORS;

  return (
    <div className="modal-backdrop" onMouseDown={onClose}>
      <div className="modal about-dialog" role="dialog" aria-label={t`About MCS`} onMouseDown={(e) => e.stopPropagation()}>
        <h2>MCS - Mission Control System</h2>
        <p className="muted">
          <Trans>Ground control station for ArduPilot and PX4 vehicles.</Trans>
        </p>
        <table className="about-table">
          <tbody>
            <tr>
              <th>
                <Trans>Version</Trans>
              </th>
              <td>
                {version ?? "?"}
                {commit ? (
                  <>
                    {" "}
                    ·{" "}
                    <Trans>
                      commit{" "}
                      <Link href={`${REPO_URL}/commit/${commit}`}>
                        <code>{short}</code>
                      </Link>
                    </Trans>
                    {__MCS_COMMIT_DATE__ && <span className="muted"> ({__MCS_COMMIT_DATE__})</span>}
                    {__MCS_DIRTY__ && (
                      <span className="muted" title={t`Built with changes that weren't committed yet`}>
                        {" "}
                        <Trans>+ local changes</Trans>
                      </span>
                    )}
                  </>
                ) : (
                  <span className="muted">
                    {" "}
                    · <Trans>commit unknown</Trans>
                  </span>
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
                <th>
                  <Trans>Bundled simulators</Trans>
                </th>
                <td>
                  <Trans>ArduPilot source:</Trans>{" "}
                  {__MCS_SITL_COMMITS__.map((c, i) => {
                    const hash = c.slice(0, 8);
                    return (
                      <span key={c}>
                        {i > 0 && ", "}
                        <Link href={`https://github.com/ArduPilot/ardupilot/tree/${c}`}>
                          <Trans>
                            commit <code>{hash}</code>
                          </Trans>
                        </Link>
                      </span>
                    );
                  })}
                  <br />
                  <Trans>Cygwin runtime source:</Trans>{" "}
                  {version?.includes("-nightly.") ? (
                    <Link href={`${REPO_URL}/releases/tag/nightly`}>
                      <Trans>MCS nightly release</Trans>
                    </Link>
                  ) : version ? (
                    <Link href={`${REPO_URL}/releases/tag/v${version}`}>
                      <Trans>MCS v{version} release</Trans>
                    </Link>
                  ) : (
                    t`MCS release page`
                  )}
                  <div className="muted">
                    <Trans>Licenses: sitl\NOTICE.txt in the program folder</Trans>
                  </div>
                </td>
              </tr>
            )}
            <tr>
              <th>
                <Trans>Created by</Trans>
              </th>
              <td>
                <Trans>
                  <Link href={`https://github.com/${first}`}>{first}</Link> and <Link href={`https://github.com/${second}`}>{second}</Link>
                </Trans>
              </td>
            </tr>
          </tbody>
        </table>
        <div className="about-buttons">
          <button onClick={onClose} autoFocus>
            <Trans>Close</Trans>
          </button>
        </div>
      </div>
    </div>
  );
}
