import { Component, type ErrorInfo, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import "@fontsource-variable/manrope";
import "@fontsource-variable/newsreader";
import "@fontsource-variable/newsreader/wght-italic.css";
import "@fontsource-variable/jetbrains-mono";
import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/layout.css";
import "./styles/components.css";
import "./styles/markdown.css";
import "./styles/settings.css";
import "./styles/providers.css";
import App from "./App";
import { api } from "./lib/api";
import { applyRenderingMode } from "./lib/rendering";
import { CairnMark } from "./components/Brand";

class AppErrorBoundary extends Component<{ children: ReactNode }, { error: Error | null }> {
  state: { error: Error | null } = { error: null };

  static getDerivedStateFromError(error: Error) {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    const detail = `${error.message} ${info.componentStack ?? ""}`.replace(/\s+/g, " ").slice(0, 300);
    void api.logFrontendEvent("error", `interface crashed: ${detail}`);
  }

  render() {
    if (this.state.error) {
      return (
        <div className="boot-screen boot-screen--fatal">
          <div className="boot-screen__mark">
            <CairnMark size={64} />
          </div>
          <div className="fatal-card" role="alert">
            <h1 className="fatal-card__title">The interface ran into a problem</h1>
            <p className="fatal-card__message">
              Reloading usually fixes this. Your conversations are saved on this device and will be
              right where you left them.
            </p>
            <p className="fatal-card__code">{this.state.error.message}</p>
            <div className="fatal-card__actions">
              <button
                type="button"
                className="btn btn--primary"
                onClick={() => window.location.reload()}
              >
                Reload Cairn
              </button>
            </div>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}

const container = document.getElementById("root");
if (!container) throw new Error("Root element not found");

applyRenderingMode();

createRoot(container).render(
  <AppErrorBoundary>
    <App />
  </AppErrorBoundary>,
);
