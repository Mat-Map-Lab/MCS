// The text of an issue report (⚙ menu > Report an issue…), and the GitHub "new issue" link for it.
import type { LogLine } from "../core/types";
import { lineText } from "../panels/debug/logStore";

export interface ReportInput {
  summary: string;
  whatHappened: string;
  steps: string;
  version: string;
  commit: string;
  dirty: boolean;
  platform: string;
  /** e.g. "ArduPlane (sysid 1), udp:14550", or "no vehicle". */
  vehicle: string;
  /** Recent log lines to attach (already chosen by the caller). */
  log: LogLine[];
  crashLog: string | null;
  /** Online mode and the requests per outside service since start (Rust's, no addresses). */
  network?: string;
}

const fence = (text: string) => "```\n" + text.replace(/```/g, "'''") + "\n```";

/** The report as Markdown (GitHub renders it; it reads fine as plain text too). */
export function reportText(r: ReportInput, opts: { withLogs?: boolean } = {}): string {
  const withLogs = opts.withLogs ?? true;
  const out: string[] = [];
  out.push("### What happened", r.whatHappened.trim() || "_(not described)_", "");
  if (r.steps.trim()) out.push("### Steps to reproduce", r.steps.trim(), "");
  out.push(
    "### System",
    `- MCS ${r.version || "?"}${r.commit ? ` (commit ${r.commit.slice(0, 7)}${r.dirty ? ", local changes" : ""})` : ""}`,
    `- Platform: ${r.platform || "?"}`,
    `- Vehicle: ${r.vehicle}`,
    "",
  );
  if (r.network?.trim()) out.push("### Network", fence(r.network.trim()), "");
  if (withLogs && r.log.length) out.push(`### System log (last ${r.log.length} lines)`, fence(r.log.map(lineText).join("\n")), "");
  if (withLogs && r.crashLog) out.push("### crash.log (end)", fence(r.crashLog.trim()), "");
  return out.join("\n").trimEnd() + "\n";
}

/** Longest link we open: browsers and GitHub refuse much longer ones. */
export const MAX_URL = 7500;

/**
 * The GitHub link that opens a new issue with the report filled in. When the whole report makes
 * the link too long, the logs are left out and the body asks for the full report to be pasted
 * (`full: false`): copy it to the clipboard first.
 */
export function newIssueUrl(repo: string, r: ReportInput): { url: string; full: boolean } {
  const link = (body: string) => `${repo}/issues/new?title=${encodeURIComponent(r.summary.trim())}&body=${encodeURIComponent(body)}`;
  const whole = link(reportText(r));
  if (whole.length <= MAX_URL) return { url: whole, full: true };
  const short = reportText(r, { withLogs: false }) + "\n### Logs\n_The full report, with logs, is on the clipboard: paste it here._\n";
  return { url: link(short), full: false };
}
