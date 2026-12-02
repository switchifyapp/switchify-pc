import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useState } from "react";
import { api, resetBrowserPanels } from "../api";
import type { CustomPanel } from "../types";
import { PanelEditor, type PanelChange } from "./PanelEditor";
import { PanelsView } from "./PanelsView";
import { usePanels } from "./usePanels";

const panel: CustomPanel = { id: "morning", version: 3, name: "Morning", description: "", rows: [[{ label: "Close", action: { type: "close" }, span: 1 }]] };
const newer: CustomPanel = { ...panel, version: 4, name: "Morning routine" };

/** Opens the editor on `panel` with save and delete answering `change` the first time. */
function openEditor(change: PanelChange) {
  vi.spyOn(api, "panelActions").mockResolvedValue([]);
  const onSave = vi.fn<(saved: CustomPanel, expected: number | null) => Promise<PanelChange | undefined>>().mockResolvedValueOnce(change).mockResolvedValue(undefined);
  const onDelete = vi.fn<(expected: number) => Promise<PanelChange | undefined>>().mockResolvedValueOnce(change).mockResolvedValue(undefined);
  const onLoad = vi.fn();
  const onClose = vi.fn();
  render(<PanelEditor panel={panel} panels={[panel]} busy={false} error={null} onClose={onClose} onSave={onSave} onDelete={onDelete} onLoad={onLoad} onDirtyChange={() => undefined} />);
  return { onSave, onDelete, onLoad, onClose };
}

/** Renames the panel in the editor and saves. */
function renameAndSave(name: string) {
  fireEvent.change(screen.getByRole("textbox", { name: "Panel name" }), { target: { value: name } });
  fireEvent.click(screen.getByRole("button", { name: "Save panel" }));
}

const changed: PanelChange = { kind: "changed", panel: newer, version: 4 };

describe("the panel editor when the saved copy changed", () => {
  afterEach(() => { cleanup(); vi.restoreAllMocks(); });

  it("sends the version it opened and asks before saving over a newer copy", async () => {
    const { onSave } = openEditor(changed);
    renameAndSave("Mine");
    expect(onSave).toHaveBeenLastCalledWith(expect.objectContaining({ name: "Mine" }), 3);
    const prompt = await screen.findByRole("alertdialog", { name: "Morning has changed" });
    expect(prompt).toHaveAccessibleDescription(/saved a newer copy of this panel while you were editing it/);
    // Every choice is a real button, and the safe one has focus first.
    expect(within(prompt).getAllByRole("button").map((button) => button.textContent)).toEqual(["Keep editing", "Load newer copy", "Save my changes"]);
    expect(within(prompt).getByRole("button", { name: "Keep editing" })).toHaveFocus();
    fireEvent.click(within(prompt).getByRole("button", { name: "Save my changes" }));
    await waitFor(() => expect(onSave).toHaveBeenCalledTimes(2));
    expect(onSave).toHaveBeenLastCalledWith(expect.objectContaining({ name: "Mine" }), 4);
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
  });

  it("loads the newer copy in place of the draft", async () => {
    const { onLoad, onSave } = openEditor(changed);
    renameAndSave("Mine");
    const prompt = await screen.findByRole("alertdialog", { name: "Morning has changed" });
    fireEvent.click(within(prompt).getByRole("button", { name: "Load newer copy" }));
    expect(onLoad).toHaveBeenCalledWith({ panel: newer, version: 4 });
    expect(screen.getByRole("textbox", { name: "Panel name" })).toHaveValue("Morning routine");
    // The next save expects the newer copy's version.
    renameAndSave("Mine again");
    await waitFor(() => expect(onSave).toHaveBeenLastCalledWith(expect.objectContaining({ name: "Mine again" }), 4));
  });

  it("keeps the draft and asks again on the next save", async () => {
    const { onSave } = openEditor(changed);
    renameAndSave("Mine");
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Keep editing" }));
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Panel name" })).toHaveValue("Mine");
    // Focus goes back to the button that found the change.
    await waitFor(() => expect(screen.getByRole("button", { name: "Save panel" })).toHaveFocus());
    fireEvent.click(screen.getByRole("button", { name: "Save panel" }));
    await waitFor(() => expect(onSave).toHaveBeenCalledTimes(2));
    expect(onSave).toHaveBeenLastCalledWith(expect.objectContaining({ name: "Mine" }), 3);
  });

  it("never makes a deleted panel again unless asked", async () => {
    const { onSave, onClose } = openEditor({ kind: "deleted" });
    renameAndSave("Mine");
    const prompt = await screen.findByRole("alertdialog", { name: "Morning was deleted" });
    expect(within(prompt).getAllByRole("button").map((button) => button.textContent)).toEqual(["Keep editing", "Discard changes", "Save it again"]);
    fireEvent.click(within(prompt).getByRole("button", { name: "Save it again" }));
    await waitFor(() => expect(onSave).toHaveBeenLastCalledWith(expect.objectContaining({ name: "Mine" }), null));
    expect(onClose).not.toHaveBeenCalled();
  });

  it("discards the draft of a deleted panel", async () => {
    const { onSave, onClose } = openEditor({ kind: "deleted" });
    renameAndSave("Mine");
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Discard changes" }));
    expect(onClose).toHaveBeenCalled();
    expect(onSave).toHaveBeenCalledTimes(1);
  });

  it("asks before deleting a panel that changed", async () => {
    const { onDelete } = openEditor(changed);
    fireEvent.click(screen.getByRole("button", { name: "Delete panel" }));
    fireEvent.click(within(screen.getByRole("alertdialog", { name: "Delete Morning?" })).getByRole("button", { name: "Delete panel" }));
    expect(onDelete).toHaveBeenLastCalledWith(3);
    const prompt = await screen.findByRole("alertdialog", { name: "Morning has changed" });
    expect(within(prompt).getAllByRole("button").map((button) => button.textContent)).toEqual(["Keep editing", "Load newer copy", "Delete anyway"]);
    fireEvent.click(within(prompt).getByRole("button", { name: "Delete anyway" }));
    await waitFor(() => expect(onDelete).toHaveBeenLastCalledWith(4));
  });

  it("returns focus to Delete panel when the user keeps the panel", async () => {
    const { onDelete } = openEditor(changed);
    fireEvent.click(screen.getByRole("button", { name: "Delete panel" }));
    fireEvent.click(within(screen.getByRole("alertdialog", { name: "Delete Morning?" })).getByRole("button", { name: "Delete panel" }));
    fireEvent.click(within(await screen.findByRole("alertdialog", { name: "Morning has changed" })).getByRole("button", { name: "Keep editing" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Delete panel" })).toHaveFocus());
    expect(onDelete).toHaveBeenCalledTimes(1);
  });

  it("goes ahead without asking when only the version moved", async () => {
    const { onSave, onDelete } = openEditor({ kind: "changed", panel: { ...panel, version: 7 }, version: 7 });
    renameAndSave("Mine");
    await waitFor(() => expect(onSave).toHaveBeenCalledTimes(2));
    expect(onSave).toHaveBeenLastCalledWith(expect.objectContaining({ name: "Mine" }), 7);
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
    // A delete does the same.
    onDelete.mockReset().mockResolvedValueOnce({ kind: "changed", panel: { ...panel, version: 8 }, version: 8 }).mockResolvedValue(undefined);
    fireEvent.click(screen.getByRole("button", { name: "Delete panel" }));
    fireEvent.click(within(screen.getByRole("alertdialog", { name: "Delete Morning?" })).getByRole("button", { name: "Delete panel" }));
    await waitFor(() => expect(onDelete).toHaveBeenLastCalledWith(8));
    expect(screen.queryByRole("alertdialog", { name: "Morning has changed" })).not.toBeInTheDocument();
  });

  it("says so when a menu was reset to default elsewhere and can load it as it came", async () => {
    vi.spyOn(api, "panelActions").mockResolvedValue([]);
    const menu: CustomPanel = { id: "builtin-editing", version: 2, name: "Editing", description: "", rows: [[{ label: "Copy", action: { type: "command", command: "copy" }, span: 1 }], [{ label: "Back", action: { type: "back" }, span: 1 }]] };
    const shipped: CustomPanel = { ...menu, version: 1, rows: [[{ label: "Paste", action: { type: "command", command: "paste" }, span: 1 }], ...menu.rows.slice(1)] };
    const onSave = vi.fn<(saved: CustomPanel, expected: number | null) => Promise<PanelChange | undefined>>().mockResolvedValueOnce({ kind: "reset", panel: shipped }).mockResolvedValue(undefined);
    const onLoad = vi.fn();
    render(<PanelEditor panel={menu} panels={[]} busy={false} error={null} builtin={{ kind: "editing", version: 2 }} onClose={vi.fn()} onSave={onSave} onDelete={vi.fn(async () => undefined)} onLoad={onLoad} onDirtyChange={() => undefined} />);
    fireEvent.click(screen.getByRole("button", { name: "Remove row 1" }));
    fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
    expect(onSave).toHaveBeenLastCalledWith(expect.anything(), 2);
    const prompt = await screen.findByRole("alertdialog", { name: "Editing was reset to default" });
    expect(prompt).toHaveAccessibleDescription(/put this menu back the way it came/);
    expect(within(prompt).getAllByRole("button").map((button) => button.textContent)).toEqual(["Keep editing", "Load default menu", "Save my changes"]);
    fireEvent.click(within(prompt).getByRole("button", { name: "Load default menu" }));
    expect(onLoad).toHaveBeenCalledWith({ panel: shipped, version: 0 });
    expect(screen.getByRole("button", { name: /^Row 1, tile 1: Paste/ })).toBeInTheDocument();
  });

  it("goes ahead silently only once per choice, then asks", async () => {
    vi.spyOn(api, "panelActions").mockResolvedValue([]);
    const onSave = vi.fn<(saved: CustomPanel, expected: number | null) => Promise<PanelChange | undefined>>()
      .mockResolvedValueOnce({ kind: "changed", panel: { ...panel, version: 7 }, version: 7 })
      .mockResolvedValueOnce({ kind: "changed", panel: { ...panel, version: 8 }, version: 8 })
      .mockResolvedValue(undefined);
    render(<PanelEditor panel={panel} panels={[panel]} busy={false} error={null} onClose={vi.fn()} onSave={onSave} onDelete={vi.fn(async () => undefined)} onDirtyChange={() => undefined} />);
    renameAndSave("Mine");
    const prompt = await screen.findByRole("alertdialog", { name: "Morning has changed" });
    expect(onSave.mock.calls.map(([, expected]) => expected)).toEqual([3, 7]);
    // The user's own choice may go ahead silently once more.
    fireEvent.click(within(prompt).getByRole("button", { name: "Save my changes" }));
    await waitFor(() => expect(onSave).toHaveBeenLastCalledWith(expect.objectContaining({ name: "Mine" }), 8));
  });

  it("puts focus back on the button when going ahead fails", async () => {
    vi.spyOn(api, "panelActions").mockResolvedValue([]);
    /** Turns the editor's buttons off while a save runs, as the page does, and fails the second save. */
    function Harness() {
      const [busy, setBusy] = useState(false);
      const [error, setError] = useState<string | null>(null);
      const [calls, setCalls] = useState(0);
      const onSave = async (): Promise<PanelChange | undefined> => {
        setBusy(true); setCalls((count) => count + 1);
        await Promise.resolve();
        setBusy(false);
        if (calls === 0) return changed;
        setError("Switchify PC could not save the panel.");
        return undefined;
      };
      return <PanelEditor panel={panel} panels={[panel]} busy={busy} error={error} onClose={vi.fn()} onSave={onSave} onDelete={vi.fn(async () => undefined)} onDirtyChange={() => undefined} />;
    }
    render(<Harness />);
    renameAndSave("Mine");
    fireEvent.click(within(await screen.findByRole("alertdialog", { name: "Morning has changed" })).getByRole("button", { name: "Save my changes" }));
    expect(await screen.findByText("Switchify PC could not save the panel.")).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("button", { name: "Save panel" })).toHaveFocus());
  });

  it("turns Reset on once the editor saves over a rearrangement made elsewhere", async () => {
    vi.spyOn(api, "panelActions").mockResolvedValue([]);
    const shipped: CustomPanel = { id: "builtin-editing", version: 1, name: "Editing", description: "", rows: [[{ label: "Copy", action: { type: "command", command: "copy" }, span: 1 }], [{ label: "Back", action: { type: "back" }, span: 1 }]] };
    const elsewhere: CustomPanel = { ...shipped, version: 3, rows: shipped.rows.slice(1) };
    // The save over it fails, so the editor stays open.
    const onSave = vi.fn<(saved: CustomPanel, expected: number | null) => Promise<PanelChange | undefined>>().mockResolvedValueOnce({ kind: "changed", panel: elsewhere, version: 3 }).mockResolvedValue(undefined);
    render(<PanelEditor panel={shipped} panels={[]} busy={false} error={null} builtin={{ kind: "editing", version: 0 }} onClose={vi.fn()} onSave={onSave} onDelete={vi.fn(async () => undefined)} onDirtyChange={() => undefined} />);
    expect(screen.getByRole("button", { name: "Reset to default" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Move row 1 down" }));
    fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
    fireEvent.click(within(await screen.findByRole("alertdialog", { name: "Editing has changed" })).getByRole("button", { name: "Save my changes" }));
    await waitFor(() => expect(onSave).toHaveBeenLastCalledWith(expect.anything(), 3));
    expect(screen.getByRole("button", { name: "Reset to default" })).toBeEnabled();
  });

  it("saves over a menu reset elsewhere as a new rearrangement", async () => {
    vi.spyOn(api, "panelActions").mockResolvedValue([]);
    const menu: CustomPanel = { id: "builtin-editing", version: 2, name: "Editing", description: "", rows: [[{ label: "Copy", action: { type: "command", command: "copy" }, span: 1 }], [{ label: "Back", action: { type: "back" }, span: 1 }]] };
    const onSave = vi.fn<(saved: CustomPanel, expected: number | null) => Promise<PanelChange | undefined>>().mockResolvedValueOnce({ kind: "reset", panel: { ...menu, rows: menu.rows.slice(1) } }).mockResolvedValue(undefined);
    render(<PanelEditor panel={menu} panels={[]} busy={false} error={null} builtin={{ kind: "editing", version: 2 }} onClose={vi.fn()} onSave={onSave} onDelete={vi.fn(async () => undefined)} onDirtyChange={() => undefined} />);
    fireEvent.click(screen.getByRole("button", { name: "Move row 1 down" }));
    fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
    fireEvent.click(within(await screen.findByRole("alertdialog", { name: "Editing was reset to default" })).getByRole("button", { name: "Save my changes" }));
    await waitFor(() => expect(onSave).toHaveBeenLastCalledWith(expect.anything(), 0));
  });
});

function Page() {
  const controller = usePanels();
  return <PanelsView controller={controller} onDirtyChange={() => undefined} />;
}

/** Another app changes a panel while the editor has it open. */
async function changeElsewhere(id: string, name: string) {
  const saved = (await api.listPanels()).find((candidate) => candidate.id === id);
  if (!saved) throw new Error("No such panel");
  await api.savePanel({ ...saved, name }, saved.version);
}

describe("the Panels page when another app changes an open panel", () => {
  beforeEach(() => {
    resetBrowserPanels();
    vi.spyOn(api, "panelActions").mockResolvedValue([]);
  });
  afterEach(() => { cleanup(); vi.restoreAllMocks(); });

  /** Creates a panel through the page and returns its id, with the editor open on it. */
  async function createOnPage() {
    render(<Page />);
    fireEvent.click(await screen.findByRole("button", { name: "Create your first panel" }));
    await screen.findByRole("textbox", { name: "Panel name" });
    const [created] = await api.listPanels();
    return created.id;
  }

  it("keeps the user's draft over the newer copy when they choose to", async () => {
    const id = await createOnPage();
    await changeElsewhere(id, "From another app");
    renameAndSave("Mine");
    const prompt = await screen.findByRole("alertdialog", { name: "New panel has changed" });
    fireEvent.click(within(prompt).getByRole("button", { name: "Save my changes" }));
    expect(await screen.findByRole("button", { name: /^Mine, / })).toBeInTheDocument();
    expect((await api.listPanels())[0]).toMatchObject({ name: "Mine", version: 3 });
  });

  it("loads the newer copy into the editor", async () => {
    const id = await createOnPage();
    await changeElsewhere(id, "From another app");
    renameAndSave("Mine");
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Load newer copy" }));
    expect(screen.getByRole("heading", { name: "From another app", level: 1 })).toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Panel name" })).toHaveValue("From another app");
    // Nothing is unsaved now, and the back button has focus.
    expect(screen.getByRole("button", { name: "Save panel" })).toBeDisabled();
    await waitFor(() => expect(screen.getByRole("button", { name: "All panels" })).toHaveFocus());
    renameAndSave("Mine after all");
    expect(await screen.findByRole("button", { name: /^Mine after all, / })).toBeInTheDocument();
  });

  it("does not bring back a panel deleted while it was open", async () => {
    const id = await createOnPage();
    await api.deletePanel(id, 1);
    renameAndSave("Mine");
    const prompt = await screen.findByRole("alertdialog", { name: "New panel was deleted" });
    expect(await api.listPanels()).toEqual([]);
    fireEvent.click(within(prompt).getByRole("button", { name: "Discard changes" }));
    expect(await screen.findByRole("button", { name: "Create your first panel" })).toBeInTheDocument();
    expect(await api.listPanels()).toEqual([]);
  });

  it("makes a deleted panel again when the user saves it again", async () => {
    const id = await createOnPage();
    await api.deletePanel(id, 1);
    renameAndSave("Mine");
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Save it again" }));
    expect(await screen.findByRole("button", { name: /^Mine, / })).toBeInTheDocument();
  });

  it("asks before putting back a menu another app rearranged again", async () => {
    render(<Page />);
    fireEvent.click(await screen.findByRole("button", { name: "Editing, not changed" }));
    await screen.findByRole("heading", { name: "Editing", level: 1 });
    // Rearranged here, then again elsewhere while the editor is open.
    fireEvent.click(screen.getByRole("button", { name: "Remove row 1" }));
    fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
    fireEvent.click(await screen.findByRole("button", { name: "Editing, rearranged" }));
    await screen.findByRole("heading", { name: "Editing", level: 1 });
    const [, editing] = await api.listBuiltinPanels();
    if (!editing.override) throw new Error("Editing is not rearranged");
    await api.saveBuiltinPanel("editing", { ...editing.override, rows: editing.override.rows.slice(1) }, 1);
    fireEvent.click(screen.getByRole("button", { name: "Reset to default" }));
    fireEvent.click(within(screen.getByRole("alertdialog", { name: "Reset Editing to default?" })).getByRole("button", { name: "Reset to default" }));
    const prompt = await screen.findByRole("alertdialog", { name: "Editing has changed" });
    expect(prompt).toHaveAccessibleDescription(/changed this menu after you opened it/);
    fireEvent.click(within(prompt).getByRole("button", { name: "Reset anyway" }));
    expect(await screen.findByRole("button", { name: "Editing, not changed" })).toBeInTheDocument();
  });
});
