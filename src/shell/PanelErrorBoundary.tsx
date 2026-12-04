// Wraps every panel: if a panel throws while rendering, only that panel shows an error (with a
// retry button). The rest of the ground station keeps running.
import { Component, type ErrorInfo, type ReactNode } from "react";
import { api } from "../core/api";

interface Props {
  name: string;
  children: ReactNode;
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
    console.error(`Panel "${this.props.name}" crashed`, error, info.componentStack);
    // Into the system log too (System Log panel), for issue reports.
    const where = info.componentStack?.trim().split("\n")[0]?.trim();
    api.systemLogWrite("error", `Panel "${this.props.name}" crashed: ${error.message}${where ? ` (${where})` : ""}`).catch(() => {});
  }

  render() {
    if (this.state.error) {
      return (
        <div className="panel-error">
          <div className="panel-error-title">The {this.props.name} panel hit an error</div>
          <pre>{this.state.error.message}</pre>
          <button onClick={() => this.setState({ error: null })}>Reload panel</button>
        </div>
      );
    }
    return this.props.children;
  }
}
