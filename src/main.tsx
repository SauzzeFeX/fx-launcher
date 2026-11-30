import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { MotionConfig } from "motion/react";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import App from "./App";
import DockApp from "./dock/DockApp";
import { useStore } from "./lib/store";
import "./index.css";

function Root() {
  // "user" follows the Windows animation setting; Performance Mode forces it.
  const reduced = useStore((s) => s.settings.reducedMotion);
  return (
    <MotionConfig reducedMotion={reduced ? "always" : "user"}>
      <App />
    </MotionConfig>
  );
}

// The Origami dock is a second window running the same bundle.
const isDock = getCurrentWebviewWindow().label === "dock";

createRoot(document.getElementById("root")!).render(<StrictMode>{isDock ? <DockApp /> : <Root />}</StrictMode>);
