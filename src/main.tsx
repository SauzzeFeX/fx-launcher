import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import App from "./App";
import DockApp from "./dock/DockApp";
import { MotionRoot } from "./lib/motionOn";
import "./index.css";

// The Origami dock is a second window running the same bundle.
const isDock = getCurrentWebviewWindow().label === "dock";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    {isDock ? (
      <DockApp />
    ) : (
      <MotionRoot>
        <App />
      </MotionRoot>
    )}
  </StrictMode>,
);
