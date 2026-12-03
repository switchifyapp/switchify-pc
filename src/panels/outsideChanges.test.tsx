import { cleanup, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { api, noOutsideChanges } from "../api";
import { captureHandler } from "../test-utils";
import type { BuiltinPanelView, CustomPanel, OutsideChanges, PanelExtrasView } from "../types";
import { builtinSummary, changedByAnotherApp, PanelsView } from "./PanelsView";
import { usePanels } from "./usePanels";

const panel: CustomPanel = { id: "p1", version: 3, name: "Morning", description: "", rows: [[{ label: "Close", action: { type: "close" }, span: 1 }]] };
const menu: BuiltinPanelView = { kind: "editing", name: "Editing", color: null, default: { ...panel, id: "builtin-editing", name: "Editing" }, override: null };

/** Opens the Panels page with these panels, menus and marks; returns the marks spy. */
function openPage(panels: CustomPanel[], builtins: BuiltinPanelView[], outside: OutsideChanges, extras: PanelExtrasView[] = []) {
  vi.spyOn(api, "listPanels").mockResolvedValue(panels);
  vi.spyOn(api, "listBuiltinPanels").mockResolvedValue(builtins);
  vi.spyOn(api, "listPanelExtras").mockResolvedValue(extras);
  vi.spyOn(api, "onPanelsChanged").mockResolvedValue(() => undefined);
  const marks = vi.spyOn(api, "listOutsideChanges").mockResolvedValue(outside);
  render(<Page />);
  return marks;
}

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
    openPage([panel, { ...panel, id: "p2", name: "Evening" }], [{ ...menu, kind: "home", name: "Home" }, menu], { panels: { p1: Date.now() }, menus: { editing: Date.now() } });
    const changed = await screen.findByRole("button", { name: /^Morning, 1 tiles, Changed by another app today at / });
    expect(changed).toHaveTextContent(/Changed by another app today at/);
    expect(screen.getByRole("button", { name: "Evening, 1 tiles" })).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("button", { name: /^Editing, not changed, changed by another app today at / })).toBeInTheDocument());
  });

  it("marks keyboard and mouse extra tiles without requiring marks from older app replies", async () => {
    openPage([], [], { panels: {}, menus: {}, extras: { keyboard: Date.now() } }, [
      { target: "keyboard", name: "Keyboard", title: "Keyboard", color: null, fixed: [], rows: panel.rows, columns: [] },
      { target: "mouse", name: "Mouse panel", title: "Mouse", color: null, fixed: [], rows: [], columns: [] },
    ]);
    await screen.findByRole("button", { name: /^Keyboard, 1 extra row, changed by another app today at / });
    expect(screen.getByRole("button", { name: "Mouse panel, keys only" })).toBeInTheDocument();
  });

  it("shows a mark that lands after the panels reloaded", async () => {
    const announce = captureHandler("onOutsideChanges");
    const marks = openPage([panel], [], noOutsideChanges);
    await screen.findByRole("button", { name: "Morning, 1 tiles" });
    marks.mockResolvedValue({ panels: { p1: Date.now() }, menus: {} });
    announce();
    await screen.findByRole("button", { name: /^Morning, 1 tiles, Changed by another app today at / });
  });
});
