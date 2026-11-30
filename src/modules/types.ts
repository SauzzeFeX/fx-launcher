import type { ComponentType } from "react";
import type { LucideIcon } from "lucide-react";
import type { Item } from "../lib/api";

export interface LaunchContext {
  item: Item;
}

/**
 * A pluggable tool. Each module gets a sidebar entry at `route` that renders
 * `uiComponent`. Frontend lifecycle hooks run around every launch; system
 * changes belong in the matching Rust hook (`backendHookId`) so they are
 * reverted even if this window is closed or crashes.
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
  onBeforeLaunch?: (ctx: LaunchContext) => void | Promise<void>;
  onAfterExit?: (ctx: LaunchContext) => void | Promise<void>;
}
