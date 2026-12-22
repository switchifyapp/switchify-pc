import { useEffect, useState } from "react";
import { api } from "../api";
import type { PanelActionEntry } from "../types";

export function usePanelActions(supplied?: PanelActionEntry[]) {
  const [catalogue, setCatalogue] = useState<PanelActionEntry[]>([]);
  useEffect(() => {
    if (supplied) return;
    void api.panelActions().then(setCatalogue).catch(() => setCatalogue([]));
  }, [supplied]);
  return supplied ?? catalogue;
}
