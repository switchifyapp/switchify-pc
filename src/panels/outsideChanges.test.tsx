import { cleanup, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { api } from "../api";
import type { BuiltinPanelView, CustomPanel } from "../types";
import { builtinSummary, changedByAnotherApp, PanelsView } from "./PanelsView";
import { usePanels } from "./usePanels";

const panel: CustomPanel = { id: "p1", version: 3, name: "Morning", description: "", rows: [[{ label: "Close", action: { type: "close" }, span: 1 }]] };
const menu: BuiltinPanelView = { kind: "editing", name: "Editing", color: null, default: { ...panel, id: "builtin-editing", name: "Editing" }, override: null };

function Page() {
  const controller = usePanels();
  return <PanelsView controller={controller} onDirtyChange={() => undefined} />;
}

describe("changes other apps made", () => {
  afterEach(() => { cleanup(); vi.restoreAllMocks(); });

  it("says when another app changed something, today or on an earlier day, without commas", () => {
    const now = new Date(2026, 11, 2, 15, 0);
    expect(changedByAnotherApp(new Date(2026, 11, 2, 14, 5).getTime(), now)).toMatch(/^changed by another app today at /);
    const earlier = changedByAnotherApp(new Date(2026, 10, 20, 9, 30).getTime(), now);
    expect(earlier).toMatch(/^changed by another app on .+ at /);
    expect(earlier).not.toContain(",");
  });

  it("adds the change to a menu's summary only when there is one", () => {
    expect(builtinSummary(menu)).toBe("not changed");
    expect(builtinSummary({ ...menu, override: menu.default }, new Date().getTime())).toMatch(/^rearranged, changed by another app today at /);
  });

  it("marks the panels and menus another app changed on the Panels page", async () => {
    vi.spyOn(api, "listPanels").mockResolvedValue([panel, { ...panel, id: "p2", name: "Evening" }]);
    vi.spyOn(api, "listBuiltinPanels").mockResolvedValue([{ ...menu, kind: "home", name: "Home" }, menu]);
    vi.spyOn(api, "listPanelExtras").mockResolvedValue([]);
    vi.spyOn(api, "onPanelsChanged").mockResolvedValue(() => undefined);
    vi.spyOn(api, "listOutsideChanges").mockResolvedValue({ panels: { p1: Date.now() }, menus: { editing: Date.now() } });
    render(<Page />);
    const changed = await screen.findByRole("button", { name: /^Morning, 1 tiles, Changed by another app today at / });
    expect(changed).toHaveTextContent(/Changed by another app today at/);
    expect(screen.getByRole("button", { name: "Evening, 1 tiles" })).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("button", { name: /^Editing, not changed, changed by another app today at / })).toBeInTheDocument());
  });

  it("shows a mark that lands after the panels reloaded", async () => {
    vi.spyOn(api, "listPanels").mockResolvedValue([panel]);
    vi.spyOn(api, "listBuiltinPanels").mockResolvedValue([]);
    vi.spyOn(api, "listPanelExtras").mockResolvedValue([]);
    vi.spyOn(api, "onPanelsChanged").mockResolvedValue(() => undefined);
    let announce: () => void = () => undefined;
    vi.spyOn(api, "onOutsideChanges").mockImplementation(async (handler) => { announce = handler; return () => undefined; });
    const marks = vi.spyOn(api, "listOutsideChanges").mockResolvedValue({ panels: {}, menus: {} });
    render(<Page />);
    await screen.findByRole("button", { name: "Morning, 1 tiles" });
    marks.mockResolvedValue({ panels: { p1: Date.now() }, menus: {} });
    announce();
    await screen.findByRole("button", { name: /^Morning, 1 tiles, Changed by another app today at / });
  });
});
