import "./compat";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { ErrorBoundary, staticT } from "./boundary";
import { ReadOnlyBanner } from "./readonlybanner";
// the brand's type, bundled (the app's security policy allows no web fonts)
import "@fontsource-variable/bricolage-grotesque/opsz.css";
import "@fontsource-variable/open-sans/index.css";
import "@fontsource/ibm-plex-mono/400.css";
import "@fontsource/ibm-plex-mono/500.css";
import "@fontsource/ibm-plex-mono/600.css";
import "./styles/main.scss";
import { onMobileApp } from "./engine";
import { applyUiSize, loadUiSize } from "./uiscale";
import { keepFocusedFieldInView } from "./keyboard";
import { loadViewMath } from "./viewmath";
import { startDebugLog } from "./debug/log";

// phones: the interface size the person chose, before the first layout (uiscale.ts)
if (onMobileApp) {
  applyUiSize(loadUiSize());
  keepFocusedFieldInView();
}

startDebugLog();

const start = () =>
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <ErrorBoundary
        fallback={() => (
          <div style={{ padding: 32, font: "15px system-ui, sans-serif" }}>
            <b>{staticT("main.problem")}</b>
            <p>{staticT("main.problemBody")}</p>
          </div>
        )}
      >
        <App />
        <ReadOnlyBanner />
      </ErrorBoundary>
    </StrictMode>
  );

// The view's maths (Rust, as WebAssembly: viewmath.ts) is ready before the first frame: a few kilobytes that are already
// here, so there is nothing to wait for. The window opens without it too: only what it previews is missing.
loadViewMath().then(start, (e) => {
  console.error("the view's maths did not start:", e);
  start();
});
