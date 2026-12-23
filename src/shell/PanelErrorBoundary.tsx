// Wraps every panel: if a panel throws while rendering, only that panel shows an error (with a
// retry button). The rest of the ground station keeps running. Also wraps dialogs loaded on demand
// (`renderError` draws the error in their place), so one that fails to load can't blank the app.
import { Trans } from "@lingui/react/macro";
import { Component, type ErrorInfo, type ReactNode } from "react";
import { api } from "../core/api";
import { stackFrames } from "../core/errorStack";

interface Props {
  name: string;
  children: ReactNode;
  /** Draws the error instead of the panel's box (e.g. a dialog's own window). */
  renderError?: (error: Error, retry: () => void) => ReactNode;
  /** What it wraps, for the log line ("Panel … crashed" / "Dialog … failed"). Default panel. */
  kind?: "panel" | "dialog";
}
interface State {
  error: Error | null;
}

export class PanelErrorBoundary extends Component<Props, State> {
  state: State = { error: null };

  static getDerivedStateFromError(error: Error): State {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    const what = this.props.kind === "dialog" ? `Dialog "${this.props.name}" failed` : `Panel "${this.props.name}" crashed`;
    console.error(what, error, info.componentStack);
    // Into the system log too (System Log panel), for issue reports.
    // The component it was in, and where in the code it was thrown.
    const where = info.componentStack?.trim().split("\n")[0]?.trim();
    const stack = stackFrames(error);
    api.systemLogWrite("error", `${what}: ${error.message}${where ? ` (${where})` : ""}${stack ? ` at ${stack}` : ""}`).catch(() => {});
  }

  render() {
    if (this.state.error) {
      if (this.props.renderError) return this.props.renderError(this.state.error, () => this.setState({ error: null }));
      const name = this.props.name;
      return (
        <div className="panel-error">
          <div className="panel-error-title">
            <Trans>The {name} panel hit an error</Trans>
          </div>
          <pre>{this.state.error.message}</pre>
          <button onClick={() => this.setState({ error: null })}>
            <Trans>Reload panel</Trans>
          </button>
        </div>
      );
    }
    return this.props.children;
  }
}
