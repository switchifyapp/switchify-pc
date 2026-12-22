import { useEffect, useState } from "react";
import { api } from "../api";
import type { PanelActionEntry } from "../types";
import { Button } from "../ui/controls";
import { FeedbackMessage } from "../ui/patterns";

export type ActionLibrary =
  | { status: "loading" | "ready"; catalogue: PanelActionEntry[] }
  | { status: "failed"; catalogue: []; retry: () => void };

export function usePanelActions(supplied?: ActionLibrary): ActionLibrary {
  const [library, setLibrary] = useState<ActionLibrary>({ status: "loading", catalogue: [] });
  useEffect(() => {
    if (supplied || library.status !== "loading") return;
    let active = true;
    const retry = () => setLibrary({ status: "loading", catalogue: [] });
    void api.panelActions().then((catalogue) => {
      if (active) setLibrary({ status: "ready", catalogue });
    }, () => {
      if (active) setLibrary({ status: "failed", catalogue: [], retry });
    });
    return () => { active = false; };
  }, [supplied, library.status]);
  return supplied ?? library;
}

export function ActionLibraryError({ library }: { library: ActionLibrary }) {
  if (library.status !== "failed") return null;
  return <FeedbackMessage>Could not load actions and icons. <Button className="secondary" onClick={library.retry}>Retry loading actions</Button></FeedbackMessage>;
}
