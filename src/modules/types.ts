import type { ComponentType } from "react";
import type { LucideIcon } from "lucide-react";

/**
 * A pluggable tool. Each module gets a sidebar entry at `route` that renders
 * `uiComponent`. Anything that changes the system around a launch belongs in
 * the matching Rust hook (`backendHookId`), so it's undone even if this
 * window is closed or crashes.
 */
export interface AppModule {
  id: string;
  name: string;
  description: string;
  icon: LucideIcon;
  route: string;
  uiComponent: ComponentType;
  /** id of the `LaunchHook` in src-tauri/src/modules/ */
  backendHookId?: string;
}
