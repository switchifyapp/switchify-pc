import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { App } from "../App";
import { api, browserState, resetBrowserPanels } from "../api";
import { captureHandler, panelCatalogue, settle } from "../test-utils";
import type { CustomPanel, PanelReview } from "../types";

const linked: CustomPanel = { id: "linked", version: 1, name: "Greetings", description: "", rows: [[{ label: "Hi", showIcon: true, action: { type: "text", text: "Good morning" }, span: 1 }]] };
const root: CustomPanel = { ...linked, id: "root", name: "Start", rows: [[{ label: "Next", action: { type: "openCustomPanel", id: linked.id }, span: 1 }]] };
const review: PanelReview = { token: "first", matches: [], copyLimit: null, panels: [linked, root], roots: [root.id], originalNames: [linked.name, root.name] };
const button = (name: string) => screen.getByRole("button", { name });
const click = (name: string) => fireEvent.click(button(name));

beforeEach(() => {
  resetBrowserPanels();
  vi.spyOn(api, "state").mockResolvedValue({ ...browserState, setup: { ...browserState.setup, autoOpenEligible: false } });
  vi.spyOn(api, "cancelPanelTransfer").mockResolvedValue(undefined);
});

afterEach(() => { cleanup(); vi.restoreAllMocks(); });

async function openPanels() {
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Panels" }));
}

it("exports selected saved panels with linked names and returns to review after Save As cancellation", async () => {
  vi.spyOn(api, "listPanels").mockResolvedValue([{ ...linked, rows: root.rows }, root]);
  vi.spyOn(api, "panelActions").mockResolvedValue(panelCatalogue);
  const prepare = vi.spyOn(api, "reviewPanelExport").mockResolvedValue(review);
  const save = vi.spyOn(api, "savePanelExport").mockResolvedValueOnce(false).mockResolvedValue(true);
  await openPanels();
  click("Export panels");
  expect(button("Review export")).toBeDisabled();
  click("Select all");
  fireEvent.click(screen.getByRole("checkbox", { name: linked.name }));
  click("Review export");
  expect(await screen.findByText(/not encrypted/)).toBeVisible();
  expect(prepare).toHaveBeenCalledWith([root.id]);
  expect(screen.getByText("Included by a link")).toBeVisible();
  expect(button("Cancel")).toHaveFocus();
  expect(screen.getByRole("img", { name: "Picture of Greetings: Hi" }).querySelector(".lucide-text-cursor-input")).toBeInTheDocument();
  click("Tile actions for Greetings");
  expect(screen.getByText(/Good morning/)).toBeVisible();
  click("Save as...");
  fireEvent.click(await screen.findByRole("button", { name: "Save as..." }));
  expect(save).toHaveBeenLastCalledWith(review.token);
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
});

it("returns focus to Import panels when the native picker closes without a file", async () => {
  vi.spyOn(api, "reviewPanelImport").mockResolvedValue(null);
  await openPanels();
  const opener = button("Import panels");
  opener.focus();
  fireEvent.click(opener);
  await waitFor(() => expect(opener).toHaveFocus());
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(api.cancelPanelTransfer).not.toHaveBeenCalled();
});

it("lists each imported step separately even when text looks like another step", async () => {
  const panel: CustomPanel = { ...linked, rows: [[{ label: "Send", span: 1, action: { type: "sequence", steps: [
    { type: "text", text: 'Hello", then Press Enter, then Type "Bye' },
    { type: "key", keys: ["Enter"] },
  ] } }]] };
  vi.spyOn(api, "reviewPanelImport").mockResolvedValue({ ...review, panels: [panel, root] });
  await openPanels();
  click("Import panels");
  fireEvent.click(await screen.findByRole("button", { name: "Tile actions for Greetings" }));
  const steps = within(screen.getByRole("list", { name: "Actions for Send" })).getAllByRole("listitem");
  expect(steps.map((step) => step.textContent)).toEqual(['Type "Hello", then Press Enter, then Type "Bye"', "Press Enter"]);
});

it("inspects without running tiles, reconfirms a stale copy and focuses the selected panel", async () => {
  const updated = { ...review, token: "second", panels: [linked, { ...root, name: "Start 2" }] };
  const list = vi.spyOn(api, "listPanels").mockResolvedValue([]);
  const prepare = vi.spyOn(api, "reviewPanelImport").mockResolvedValue(review);
  const confirm = vi.spyOn(api, "confirmPanelImport").mockResolvedValueOnce(updated).mockResolvedValue(null);
  const tryPanel = vi.spyOn(api, "tryPanel");
  await openPanels();
  click("Import panels");
  expect(await screen.findByRole("img", { name: /Picture of Greetings/ })).toBeVisible();
  expect(prepare).toHaveBeenCalledWith(false);
  expect(screen.queryByRole("checkbox", { name: "Update existing panels" })).toBeNull();
  click("Tile actions for Greetings");
  expect(screen.getByText(/Good morning/)).toBeVisible();
  click("Tile actions for Start");
  expect(screen.getByText(/Open Greetings/)).toBeVisible();
  expect(tryPanel).not.toHaveBeenCalled();
  expect(confirm).not.toHaveBeenCalled();
  click("Import copies");
  expect(await screen.findByText(/updated names/)).toBeVisible();
  expect(screen.getByText("Name in file: Start")).toBeVisible();
  expect(button("Cancel")).toHaveFocus();
  expect(confirm).toHaveBeenCalledTimes(1);
  list.mockResolvedValue(updated.panels);
  click("Import copies");
  await waitFor(() => expect(button("Start 2, 1 tiles")).toHaveFocus());
  expect(confirm).toHaveBeenLastCalledWith(updated.token, "copies");
});

it("drains startup and later file opens one at a time, even after an invalid file", async () => {
  const opened = captureHandler("onPanelFileOpen");
  const pending = vi.spyOn(api, "panelFilePending").mockResolvedValueOnce(true).mockResolvedValue(false);
  const prepare = vi.spyOn(api, "reviewPanelImport").mockResolvedValueOnce(review).mockRejectedValueOnce("Unsupported tile action");
  render(<App />);
  await screen.findByRole("button", { name: "Import copies" });
  pending.mockResolvedValueOnce(true);
  act(() => opened());
  await settle();
  expect(prepare).toHaveBeenCalledTimes(1);
  fireEvent.keyDown(button("Cancel"), { key: "Escape" });
  expect(await screen.findByText("Unsupported tile action")).toHaveAttribute("role", "alert");
  expect(api.cancelPanelTransfer).toHaveBeenCalledWith(review.token);
  expect(prepare).toHaveBeenNthCalledWith(2, true);
  click("Cancel");
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("waits for the editor to close and protects unsaved changes", async () => {
  const opened = captureHandler("onPanelFileOpen");
  const pending = vi.spyOn(api, "panelFilePending").mockResolvedValue(false);
  const prepare = vi.spyOn(api, "reviewPanelImport").mockResolvedValue(review);
  const exportPanel = vi.spyOn(api, "reviewPanelExport").mockResolvedValue(review);
  await openPanels();
  click("New panel");
  const name = await screen.findByRole("textbox", { name: "Panel name" });
  click("Export panel");
  await screen.findByRole("button", { name: "Save as..." });
  expect(exportPanel).toHaveBeenCalledWith([(await api.listPanels())[0].id]);
  click("Cancel");
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  fireEvent.change(name, { target: { value: "Draft" } });
  expect(button("Save before exporting")).toBeDisabled();
  pending.mockResolvedValueOnce(true);
  act(() => opened());
  await settle();
  expect(prepare).not.toHaveBeenCalled();
  expect(name).toHaveValue("Draft");
  click("Save panel");
  await screen.findByRole("button", { name: "Import copies" });
  expect((await api.listPanels())[0].name).toBe("Draft");
});

it("requires explicit updates, shows replacements and resets after a stale review", async () => {
  const saved = { ...root, id: "local" };
  const duplicate = {
    ...review, matches: [null, saved],
    panels: [linked, { ...root, name: "Start (2)" }],
  };
  vi.spyOn(api, "listPanels").mockResolvedValue([saved]);
  vi.spyOn(api, "reviewPanelImport").mockResolvedValue(duplicate);
  const confirm = vi.spyOn(api, "confirmPanelImport")
    .mockResolvedValueOnce({ ...duplicate, token: "next", copyLimit: "No space for copies." })
    .mockResolvedValue(null);
  await openPanels();
  click("Import panels");
  const update = () => screen.getByRole("checkbox", { name: "Update existing panels" });
  expect(await screen.findByRole("button", { name: "Import copies" })).toBeEnabled();
  expect(update()).not.toBeChecked();
  expect(screen.getByRole("heading", { name: "Start (2)" })).toBeVisible();
  fireEvent.click(update());
  expect(screen.getByText(/edits to those panels will be lost/)).toBeVisible();
  expect(screen.getByText("Replace saved panel")).toBeVisible();
  expect(screen.getByText("Add new panel")).toBeVisible();
  expect(screen.getByRole("heading", { name: "Start" })).toBeVisible();
  expect(confirm).not.toHaveBeenCalled();
  click("Confirm updates");
  expect(await screen.findByText("No space for copies.")).toBeVisible();
  expect(button("Import copies")).toBeDisabled();
  expect(update()).not.toBeChecked();
  fireEvent.click(update());
  click("Confirm updates");
  await waitFor(() => expect(button("Start, 1 tiles")).toHaveFocus());
  expect(confirm).toHaveBeenLastCalledWith("next", "update");
});
