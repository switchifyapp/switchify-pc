import { useState } from "react";
import { api } from "../api";
import type { ExternalUrl } from "../externalUrls";

/** External links need an explicit opener call because automatic webview link opening is disabled. */
export function useOpenUrl(url: ExternalUrl) {
  const [state, setState] = useState<"idle" | "opening" | "failed">("idle");
  const open = async () => {
    setState("opening");
    try { await api.openUrl(url); setState("idle"); }
    catch { setState("failed"); }
  };
  return { open, busy: state === "opening", failed: state === "failed" };
}
