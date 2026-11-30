import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { MotionConfig } from "motion/react";
import App from "./App";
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

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <Root />
  </StrictMode>,
);
