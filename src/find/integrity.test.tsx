import { fireEvent, render, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../App";
import { api, browserState } from "../api";
import { available, index, pageLabels, sections, settingsCategories, settingsCategory, type FindContext, type Page } from "./index";
import { openSettingsCategory, signedIn, signedOut } from "../test-utils";
import { scannerCardNames } from "../scanning/useScanning";

// Every entry in the index must land somewhere real: a page the nav reaches,
// a section that renders there, and an element marked with its id. Jumps,
// the strip and Also see all rely on it, so the index can never drift from
// the UI without this test saying so.
describe("the index matches the rendered app", () => {
  const original = structuredClone(browserState);
  beforeEach(() => {
    Object.assign(browserState, structuredClone(original));
    browserState.setup = { shown: true, completed: true, autoOpenEligible: false };
    browserState.capabilities = { ...browserState.capabilities, cursorOverlay: true };
    vi.spyOn(api, "accountStatus").mockResolvedValue(signedOut);
    vi.spyOn(api, "account").mockResolvedValue(signedOut);
    vi.spyOn(api, "settingsSync").mockResolvedValue({ status: "upToDate", lastSyncedAt: null, message: null });
  });
  afterEach(() => { vi.restoreAllMocks(); });

  // A test that times out goes on running while the next one renders. Each
  // test looks only inside its own app, which is gone by then, so it cannot
  // click in another test's.
  const renderApp = async () => {
    const { container } = render(<App />);
    const app = within(container);
    await app.findByRole("heading", { name: "Switchify PC" });
    const open = async (page: Page) => {
      fireEvent.click(app.getByRole("button", { name: pageLabels[page] }));
      await waitFor(() => expect(app.getByRole("button", { name: pageLabels[page] })).toHaveAttribute("aria-current", "page"));
    };
    // These tests run with accounts available, so the menu shows each category's usual title.
    // A category stays open until another is chosen, so it is opened once for the entries that follow in it.
    let openCategory: string | null = null;
    const openSettingsSection = async (section: string) => {
      const category = settingsCategories.find(({ id }) => id === settingsCategory(section))!;
      if (category.id === openCategory) return;
      await openSettingsCategory(category.title, app);
      openCategory = category.id;
    };
    const marked = (attribute: "section" | "setting", id: string) => container.querySelector(`[data-${attribute}="${id}"]`);
    return { app, open, openSettingsSection, marked };
  };

  const pages = Object.keys(pageLabels) as Page[];

  // One test a page: the walk of them all in one test ran close to the time
  // limit when the whole suite ran in parallel.
  it.for(pages)("renders a section and a marked element for every entry on the %s page", async (page) => {
    const { app, open, openSettingsSection, marked } = await renderApp();
    const builtins = await api.listBuiltinPanels();
    const ctx: FindContext = {
      state: structuredClone(browserState), settings: browserState.settings, config: null, scan: null, bindings: [], holdIntervalMs: 1000,
      panels: [], builtins, account: signedOut,
    };
    await open(page);
    if (page === "panels") await app.findByRole("heading", { name: "Built-in menus and panels" });
    for (const section of sections[page]) {
      if (section.when && !section.when(ctx)) continue;
      if (page === "settings") await openSettingsSection(section.id);
      await waitFor(() => expect(marked("section", section.id), `${page} section ${section.id}`).not.toBeNull());
    }
    for (const e of index) {
      if (e.page !== page || !available(e, ctx)) continue;
      if (page === "settings") await openSettingsSection(e.section);
      if (e.area) {
        fireEvent.click(app.getByRole("button", { name: `Customise ${scannerCardNames[e.area].toLowerCase()}` }));
        await app.findByRole("button", { name: "Back to scanning settings" });
      }
      await waitFor(() => expect(marked("setting", e.id), `${page} setting ${e.id}`).not.toBeNull());
      if (e.area) {
        fireEvent.click(app.getByRole("button", { name: "Back to scanning settings" }));
        await app.findByRole("button", { name: "Customise point scanning" });
      }
    }
  });

  it("marks the settings that only a signed-in account shows", async () => {
    vi.spyOn(api, "accountStatus").mockResolvedValue(signedIn);
    vi.spyOn(api, "account").mockResolvedValue(signedIn);
    const { open, openSettingsSection, marked } = await renderApp();
    await open("settings");
    await openSettingsSection("account");
    await waitFor(() => expect(marked("setting", "auto-approve")).not.toBeNull());
    expect(marked("setting", "sync-switches")).not.toBeNull();
  });

  it("gives every page in the nav an entry in the index", () => {
    for (const page of pages) {
      if (page === "home") continue;
      expect(index.some((e) => e.page === page), `${page} has entries`).toBe(true);
    }
  });
});
