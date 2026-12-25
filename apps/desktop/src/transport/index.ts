import type { Transport } from "@sentinel/shared-types";
import { unavailableTransport } from "./unavailable";

// A module constant, not a call: the bundler folds it, so release builds drop the mock chunk entirely.
const MOCK_MODE = import.meta.env.DEV === true || import.meta.env.VITE_SENTINEL_MOCK === "1";

/** True when the mock transport is in use. Allowed only in dev builds and `VITE_SENTINEL_MOCK=1` demo builds. */
export function isMockMode(): boolean {
  return MOCK_MODE;
}

/** The only place that chooses a transport. The mock is never a fallback. */
export async function createTransport(): Promise<Transport> {
  if (MOCK_MODE) {
    return new (await import("./mock")).MockTransport();
  }
  // Only inside the Tauri webview. A plain browser never gets a backend, and never the mock.
  if (typeof window !== "undefined" && "__TAURI_INTERNALS__" in window) {
    return new (await import("./tauri")).TauriTransport();
  }
  return unavailableTransport;
}
