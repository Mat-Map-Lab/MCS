// HELP screen: about MCS — version (app version + the git commit the build was made from, stamped
// by vite.config.ts), the GitHub repository, and its authors. Links open in the system browser.
import { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { openUrl } from "@tauri-apps/plugin-opener";

const REPO_URL = "https://github.com/f16v1per/MCS";
const AUTHORS = ["f16v1per", "Mike111177"];

function Link({ href, children }: { href: string; children: React.ReactNode }) {
  return (
    <a
      href={href}
      onClick={(e) => {
        e.preventDefault();
        openUrl(href).catch(() => {});
      }}
      title={href}
    >
      {children}
    </a>
  );
}

export function HelpView() {
  const [version, setVersion] = useState<string | null>(null);
  useEffect(() => {
    getVersion().then(setVersion, () => setVersion(null));
  }, []);
  const commit = __MCS_COMMIT__;
  const short = commit.slice(0, 7);

  return (
    <div className="help-page">
      <h2>MCS - Mission Control System</h2>
      <p className="muted">Ground control station for ArduPilot and PX4 vehicles.</p>
      <table className="help-about">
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
    </div>
  );
}
