import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { maxLabelChars, maxTextChars } from "./actions";
import { PanelEditor, type BuiltinEditing, type ExtrasEditing } from "./PanelEditor";
import { api } from "../api";
import { panelCatalogue } from "../test-utils";
import type { CustomPanel, PanelCell } from "../types";

const starter = (): CustomPanel => ({
  id: "greetings", version: 1, name: "Greetings", description: "",
  rows: [
    [{ label: "Keyboard", action: { type: "openPanel", panel: "keyboard" }, span: 1 }, { label: "Mouse", action: { type: "openPanel", panel: "mouse" }, span: 1 }],
    [{ label: "Back", action: { type: "back" }, span: 1 }, { label: "Close", action: { type: "close" }, span: 1 }],
  ],
});
const other: CustomPanel = { id: "board", version: 1, name: "Board", description: "", rows: [[{ label: "Back", action: { type: "back" }, span: 1 }]] };

function mount(panel = starter(), extras?: ExtrasEditing, builtin?: BuiltinEditing) {
  const onSaveExtras = vi.fn(async () => undefined);
  vi.spyOn(api, "panelActions").mockResolvedValue(panelCatalogue);
  const onSave = vi.fn(async (_panel: CustomPanel) => undefined);
  const onClose = vi.fn();
  const onDelete = vi.fn(async () => undefined);
  const onDirtyChange = vi.fn();
  render(<PanelEditor builtin={builtin} extras={extras} onSaveExtras={onSaveExtras} panel={panel} panels={[panel, other]} theme="dark" busy={false} error={null} onClose={onClose} onSave={onSave} onDelete={onDelete} onDirtyChange={onDirtyChange} onTry={vi.fn()} onExport={vi.fn()} />);
  return { onSave, onSaveExtras, onClose, onDelete, onDirtyChange };
}

describe("PanelEditor", () => {
  afterEach(() => vi.restoreAllMocks());

  it.each(["keyboard", "mouse", "custom", "menu"])("offers the supported prediction actions when editing %s", async (target) => {
    const builtin = target === "menu" ? { kind: "editing", version: 1 } : undefined;
    const extras = target === "custom" || builtin ? undefined : { target, title: target, fixed: [], columns: [], hasTiles: false };
    const { onSaveExtras, onSave } = mount({ ...starter(), rows: [] }, extras, builtin);
    fireEvent.click(screen.getByRole("button", { name: "Add row" }));
    await screen.findByRole("button", { name: "Copy" });
    const predictions = { name: "Predictions" };
    const prediction = { name: "Prediction" };
    if (target !== "keyboard") expect(screen.queryByRole("button", predictions)).not.toBeInTheDocument();
    if (target === "mouse" || builtin) {
      expect(screen.queryByRole("button", prediction)).not.toBeInTheDocument();
      return;
    }
    fireEvent.click(screen.getByRole("button", prediction));
    const row = [[expect.objectContaining({ label: "Prediction", action: { type: "prediction" } })]];
    if (target === "custom") {
      fireEvent.click(screen.getByRole("button", { name: "Save panel" }));
      expect(onSave).toHaveBeenCalledWith(expect.objectContaining({ rows: row }), 1);
      return;
    }
    fireEvent.click(screen.getByRole("button", { name: "Add column" }));
    fireEvent.click(screen.getByRole("button", predictions));
    fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
    const tiles = [[expect.objectContaining({ label: "Predictions", action: { type: "predictions" } })]];
    expect(onSaveExtras).toHaveBeenCalledWith(row, tiles);
  });

  it.each<[string, PanelCell, boolean]>([
    ["only types text", { label: "Hello", action: { type: "text", text: "Hello" }, span: 1 }, true],
    ["has Back", { label: "Back", action: { type: "back" }, span: 1 }, false],
    ["has Close", { label: "Close", action: { type: "close" }, span: 1 }, false],
  ])("says whether scanning adds Back when the panel %s", (_, cell, added) => {
    mount({ ...starter(), rows: [[cell]] });
    const note = screen.queryByText("This panel has no Back, Home or Close tile, so scanning adds a Back tile in a row of its own below it.");
    expect(note !== null).toBe(added);
  });

  it.each([{}, { showIcon: false }])("shows icons on saved and new tiles without a toggle (%j)", async (legacy) => {
    const panel = starter();
    Object.assign(panel.rows[0][0], legacy);
    mount(panel);
    const keyboard = screen.getByRole("button", { name: /Row 1, tile 1: Keyboard/ });
    fireEvent.click(keyboard);
    const copy = await screen.findByRole("button", { name: "Copy" });
    expect(copy.querySelector(".action-icon")).toHaveAttribute("aria-hidden", "true");
    expect(screen.queryByRole("checkbox", { name: "Show action icon" })).not.toBeInTheDocument();
    expect(keyboard.querySelector(".lucide-keyboard")).toHaveAttribute("aria-hidden", "true");
    fireEvent.click(copy);
    expect(keyboard.querySelector(".lucide-copy")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Add tile to row 1" }));
    const added = screen.getByRole("button", { name: /Row 1, tile 3: Back/ });
    expect(added.querySelector(".lucide-arrow-left")).toBeInTheDocument();
  });

  it("edits a tile's label, width and action from the searchable library", async () => {
    const { onSave, onDirtyChange } = mount();
    expect(screen.getByRole("button", { name: "Save panel" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: /Row 1, tile 1: Keyboard/ }));
    expect(screen.getByRole("heading", { name: "Row 1, tile 1" })).toBeInTheDocument();
    await screen.findByRole("button", { name: "Copy" });

    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "clip" } });
    expect(screen.getAllByRole("group").filter((group) => group.classList.contains("action-group")).map((group) => group.getAttribute("aria-label"))).toEqual(["Editing"]);
    expect(within(screen.getByRole("group", { name: "Editing" })).getAllByRole("button").map((option) => option.textContent)).toEqual(["Copy"]);
    fireEvent.click(screen.getByRole("button", { name: "Copy" }));
    expect(screen.getByRole("button", { name: "Copy" })).toHaveAttribute("aria-pressed", "true");
    // The label follows the action while it was the default one.
    expect(screen.getByRole("textbox", { name: "Label" })).toHaveValue("Copy");
    expect(screen.getByText("Copy", { selector: ".tile-action-current" })).toBeInTheDocument();
    fireEvent.change(screen.getByRole("textbox", { name: "Label" }), { target: { value: "Copy it" } });
    fireEvent.change(screen.getByRole("combobox", { name: "Tile width" }), { target: { value: "2" } });
    expect(onDirtyChange).toHaveBeenLastCalledWith(true);

    fireEvent.click(screen.getByRole("button", { name: "Save panel" }));
    await waitFor(() => expect(onSave).toHaveBeenCalled());
    const saved = onSave.mock.calls[0][0];
    expect(saved.rows[0][0]).toEqual({ label: "Copy it", action: { type: "command", command: "copy" }, span: 2 });
    expect(saved.rows[1]).toHaveLength(2);
  });

  it("preserves whitespace steps when editing an imported sequence at the Unicode limit", async () => {
    const panel = starter();
    const text = "\u{1F33B}".repeat(maxTextChars);
    const label = "\u{1F33B}".repeat(maxLabelChars);
    panel.rows[0][0] = { label, span: 1, action: { type: "sequence", steps: [
      { type: "text", text }, { type: "text", text: " " },
      { type: "text", text: "\t" }, { type: "text", text: "\n" },
    ] } };
    const { onSave } = mount(panel);
    fireEvent.click(screen.getByRole("button", { name: /Row 1, tile 1:/ }));
    await screen.findByRole("button", { name: "Copy" });
    fireEvent.change(screen.getByRole("textbox", { name: "Label" }), { target: { value: "Send" } });
    const save = screen.getByRole("button", { name: "Save panel" });
    expect(save).toBeEnabled();
    const field = screen.getByRole("textbox", { name: "Text to type" });
    expect(field).not.toHaveAttribute("maxlength");
    fireEvent.change(field, { target: { value: "x" + text } });
    expect(field).toHaveValue("x" + text);
    expect(save).toBeDisabled();
    fireEvent.change(field, { target: { value: text } });
    fireEvent.click(save);
    await waitFor(() => expect(onSave).toHaveBeenCalled());
    expect(onSave.mock.calls[0][0].rows[0][0]).toEqual({ ...panel.rows[0][0], label: "Send" });
  });

  it("adds, edits, moves and removes steps before saving one tile", async () => {
    const { onSave } = mount();
    const click = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));
    click(/Row 1, tile 1: Keyboard/);
    await screen.findByRole("button", { name: "Copy" });
    click("Copy");
    click("Add action");
    expect(screen.getByRole("button", { name: "Save panel" })).toBeDisabled();
    expect(screen.queryByRole("button", { name: "Open a panel" })).toBeNull();
    fireEvent.change(screen.getByRole("textbox", { name: "Text to type" }), { target: { value: "Hello" } });
    click("Move action up");
    click("Add action");
    click("Remove action");
    fireEvent.change(screen.getByRole("combobox", { name: "Action to edit" }), { target: { value: "1" } });
    click("Press keys");
    fireEvent.keyDown(screen.getByRole("textbox", { name: "Keys" }), { key: "Enter" });
    click("Save panel");
    await waitFor(() => expect(onSave).toHaveBeenCalled());
    expect(onSave.mock.calls[0][0].rows[0][0].action).toEqual({
      type: "sequence", steps: [{ type: "text", text: "Hello" }, { type: "key", keys: ["Enter"] }],
    });
  });

  it("offers repeating only for keys that can repeat and saves it on the tile", async () => {
    const { onSave } = mount();
    fireEvent.click(screen.getByRole("button", { name: /Row 2, tile 2: Close/ }));
    await screen.findByRole("button", { name: "Press keys" });
    fireEvent.click(screen.getByRole("button", { name: "Press keys" }));
    const recorder = screen.getByRole("textbox", { name: "Keys" });
    fireEvent.keyDown(recorder, { key: "s", ctrlKey: true });
    expect(screen.queryByRole("checkbox", { name: "Repeat this key" })).not.toBeInTheDocument();
    fireEvent.keyDown(recorder, { key: "ArrowDown" });
    const repeat = screen.getByRole("checkbox", { name: "Repeat this key" });
    expect(repeat).not.toBeChecked();
    const hold = screen.getByRole("checkbox", { name: "Hold this key" });
    fireEvent.click(hold);
    expect(hold).toBeChecked();
    fireEvent.click(repeat);
    expect(hold).not.toBeChecked();
    expect(screen.getByRole("checkbox", { name: "Repeat this key" })).toBeChecked();
    expect(screen.getByText("Press Down Arrow, repeating until a switch is pressed")).toBeInTheDocument();
    // Recording another key that can repeat keeps the choice.
    fireEvent.keyDown(recorder, { key: "ArrowUp", shiftKey: true });
    expect(screen.getByRole("checkbox", { name: "Repeat this key" })).toBeChecked();
    fireEvent.click(screen.getByRole("button", { name: "Save panel" }));
    await waitFor(() => expect(onSave).toHaveBeenCalled());
    expect(onSave.mock.calls[0][0].rows[1][1].action).toEqual({ type: "key", keys: ["Shift", "ArrowUp"], repeat: true });
    // A key that cannot repeat drops the choice.
    fireEvent.keyDown(screen.getByRole("textbox", { name: "Keys" }), { key: "Enter" });
    expect(screen.queryByRole("checkbox", { name: "Repeat this key" })).not.toBeInTheDocument();
    expect(screen.getByText("Press Enter")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("checkbox", { name: "Hold this key" }));
    fireEvent.keyDown(screen.getByRole("textbox", { name: "Keys" }), { key: "w" });
    expect(screen.getByText("Hold W until a switch stops it")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Save panel" }));
    await waitFor(() => expect(onSave).toHaveBeenCalledTimes(2));
    expect(onSave.mock.calls[1][0].rows[1][1].action).toEqual({ type: "key", keys: ["W"], hold: true });
    fireEvent.keyDown(screen.getByRole("textbox", { name: "Keys" }), { key: "w", shiftKey: true });
    expect(screen.queryByRole("checkbox", { name: "Hold this key" })).not.toBeInTheDocument();
  });

  it("fills in key, text and panel parameters and blocks saving until they are complete", async () => {
    const { onSave } = mount();
    fireEvent.click(screen.getByRole("button", { name: /Row 2, tile 2: Close/ }));
    await screen.findByRole("button", { name: "Press keys" });
    fireEvent.click(screen.getByRole("button", { name: "Press keys" }));
    // A template empties a label that only echoed the old action.
    expect(screen.getByRole("textbox", { name: "Label" })).toHaveValue("");
    expect(screen.getByText("Press the keys this tile should press.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Save panel" })).toBeDisabled();
    // Tab alone leaves the recorder; a modifier alone records nothing.
    const recorder = screen.getByRole("textbox", { name: "Keys" });
    expect(fireEvent.keyDown(recorder, { key: "Tab" })).toBe(true);
    fireEvent.keyDown(recorder, { key: "Control", ctrlKey: true });
    expect(recorder).toHaveValue("");
    fireEvent.keyDown(recorder, { key: "s", ctrlKey: true });
    expect(screen.getByRole("textbox", { name: "Keys" })).toHaveValue("Ctrl + S");
    expect(screen.getByRole("textbox", { name: "Label" })).toHaveValue("Ctrl+S");
    expect(screen.getByRole("button", { name: "Save panel" })).toBeEnabled();

    fireEvent.click(screen.getByRole("button", { name: "Type text" }));
    expect(screen.getByRole("button", { name: "Save panel" })).toBeDisabled();
    fireEvent.change(screen.getByRole("textbox", { name: "Text to type" }), { target: { value: "Good morning everyone" } });
    expect(screen.getByRole("textbox", { name: "Label" })).toHaveValue("Good morning");

    fireEvent.click(screen.getByRole("button", { name: "Open a panel" }));
    let chooser = screen.getByRole("dialog", { name: "Open a panel" });
    // Built-in panels come from the catalogue; the user's own panels, except this one, follow.
    expect(within(within(chooser).getByRole("group", { name: "Built in" })).getAllByRole("button").map((button) => button.textContent)).toEqual(["Keyboard", "Mouse", "Editing"]);
    expect(within(within(chooser).getByRole("group", { name: "My panels" })).getAllByRole("button").map((button) => button.textContent)).toEqual(["Board"]);
    expect(within(chooser).getByRole("button", { name: "Keyboard" }).querySelector(".lucide-keyboard")).toBeInTheDocument();
    expect(within(chooser).getByRole("button", { name: "Board" }).querySelector(".lucide-panels-top-left")).toBeInTheDocument();
    // Cancel leaves the tile as it was.
    fireEvent.click(within(chooser).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Label" })).toHaveValue("Good morning");

    fireEvent.click(screen.getByRole("button", { name: "Open a panel" }));
    fireEvent.click(within(screen.getByRole("dialog", { name: "Open a panel" })).getByRole("button", { name: "Editing" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Label" })).toHaveValue("Editing");
    expect(screen.getByText("Open Editing", { selector: ".tile-action-current" })).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Panel to open: Editing. Change" }));
    chooser = screen.getByRole("dialog", { name: "Open a panel" });
    expect(within(chooser).getByRole("button", { name: "Editing" })).toHaveAttribute("aria-pressed", "true");
    fireEvent.click(within(chooser).getByRole("button", { name: "Board" }));
    expect(screen.getByRole("textbox", { name: "Label" })).toHaveValue("Board");
    fireEvent.click(screen.getByRole("button", { name: "Save panel" }));
    await waitFor(() => expect(onSave).toHaveBeenCalled());
    expect(onSave.mock.calls[0][0].rows[1][1].action).toEqual({ type: "openCustomPanel", id: "board" });
  });

  it("waits for the library before a panel can be chosen", async () => {
    vi.spyOn(api, "panelActions").mockReturnValue(new Promise(() => undefined));
    render(<PanelEditor panel={starter()} panels={[starter(), other]} theme="dark" busy={false} error={null} onClose={vi.fn()} onSave={vi.fn(async () => undefined)} onDelete={vi.fn(async () => undefined)} onDirtyChange={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: /^Row 1, tile 1: Keyboard/ }));
    expect(screen.getByRole("button", { name: "Panel to open: none chosen. Change" })).toBeDisabled();
  });

  it("adds, moves and removes tiles and rows within the limits", async () => {
    mount();
    fireEvent.click(screen.getByRole("button", { name: "Add tile to row 1" }));
    expect(screen.getByRole("heading", { name: "Row 1, tile 3" })).toBeInTheDocument();
    expect(within(screen.getByRole("group", { name: "Row 1" })).getAllByRole("button", { name: /^Row 1, tile/ })).toHaveLength(3);
    // The row ends with its + after the new tile.
    expect(within(screen.getByRole("group", { name: "Row 1" })).getAllByRole("button").at(-1)).toHaveAccessibleName("Add tile to row 1");
    fireEvent.click(screen.getByRole("button", { name: "Move tile left" }));
    expect(screen.getByRole("heading", { name: "Row 1, tile 2" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Add row" }));
    expect(screen.getByRole("group", { name: "Row 3" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Move row 3 up" }));
    expect(screen.getByRole("heading", { name: "Row 2, tile 1" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Remove tile" }));
    // The row it was alone on goes too.
    expect(screen.queryByRole("group", { name: "Row 3" })).not.toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "No tile chosen" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Remove row 1" }));
    fireEvent.click(screen.getByRole("button", { name: "Remove row 1" }));
    expect(screen.getByText("Add at least one row.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Save panel" })).toBeDisabled();
  });

  it("shows a + wherever a tile can be created, and none where there is no room", async () => {
    const tile = (label: string) => ({ label, action: { type: "back" as const }, span: 1 });
    const full = Array.from({ length: 8 }, (_, index) => tile(`T${index + 1}`));
    mount({ ...starter(), rows: [full, [tile("Back")]] });
    // A full row has no +; one with room ends with one; and a new row can be added.
    expect(screen.queryByRole("button", { name: "Add tile to row 1" })).not.toBeInTheDocument();
    expect(within(screen.getByRole("group", { name: "Row 2" })).getByRole("button", { name: "Add tile to row 2" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Add tile to row 2" }));
    expect(screen.getByRole("heading", { name: "Row 2, tile 2" })).toBeInTheDocument();
    // Removing a tile from a row that stays puts focus on that row's +.
    fireEvent.click(screen.getByRole("button", { name: "Remove tile" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Add tile to row 2" })).toHaveFocus());
    for (let added = 2; added < 12; added++) fireEvent.click(screen.getByRole("button", { name: "Add row" }));
    expect(screen.getByRole("group", { name: "Row 12" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Add row" })).not.toBeInTheDocument();
  });

  it("takes a note about an empty row to that row's +", async () => {
    mount({ ...starter(), rows: [...starter().rows, []] });
    fireEvent.click(within(screen.getByRole("status")).getByRole("button", { name: /^Row 3:/ }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Add tile to row 3" })).toHaveFocus());
  });

  it("keeps focus and the user's labels when tiles and rows move", async () => {
    mount();
    fireEvent.click(screen.getByRole("button", { name: /Row 1, tile 1: Keyboard/ }));
    await screen.findByRole("button", { name: "Copy" });
    fireEvent.change(screen.getByRole("textbox", { name: "Label" }), { target: { value: "Letters" } });
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "cop" } });
    const right = screen.getByRole("button", { name: "Move tile right" });
    right.focus();
    fireEvent.click(right);
    expect(screen.getByRole("heading", { name: "Row 1, tile 2" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Move tile right" })).toHaveFocus();
    // The search survives the move; choosing another tile clears it.
    expect(screen.getByRole("searchbox")).toHaveValue("cop");
    // The written label stays through a change of action after the move.
    fireEvent.click(screen.getByRole("button", { name: "Copy" }));
    expect(screen.getByRole("textbox", { name: "Label" })).toHaveValue("Letters");
    // Moving the other row up carries the chosen tile down with its row.
    fireEvent.click(screen.getByRole("button", { name: "Move row 2 up" }));
    expect(screen.getByRole("heading", { name: "Row 2, tile 2" })).toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Label" })).toHaveValue("Letters");
  });

  it("asks before discarding changes or deleting", async () => {
    const { onClose, onDelete } = mount();
    fireEvent.click(screen.getByRole("button", { name: "All panels" }));
    expect(onClose).toHaveBeenCalledTimes(1);
    fireEvent.change(screen.getByRole("textbox", { name: "Panel name" }), { target: { value: "Changed" } });
    fireEvent.click(screen.getByRole("button", { name: "All panels" }));
    const discard = screen.getByRole("alertdialog", { name: "Discard unsaved changes?" });
    expect(within(discard).getByRole("button", { name: "Keep editing" })).toHaveFocus();
    fireEvent.click(within(discard).getByRole("button", { name: "Keep editing" }));
    expect(onClose).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(screen.getByRole("button", { name: "All panels" })).toHaveFocus());
    fireEvent.click(screen.getByRole("button", { name: "Delete panel" }));
    const confirm = screen.getByRole("alertdialog", { name: "Delete Greetings?" });
    expect(within(confirm).getByRole("button", { name: "Keep editing" })).toHaveFocus();
    fireEvent.click(within(confirm).getByRole("button", { name: "Delete panel" }));
    await waitFor(() => expect(onDelete).toHaveBeenCalled());
  });

  it("allows Try and Export again after restoring an icon tile's colour", async () => {
    const panel = starter();
    panel.rows[0][0] = { ...panel.rows[0][0], color: "green", showIcon: true };
    const { onClose } = mount(panel);
    fireEvent.click(screen.getByRole("button", { name: /Row 1, tile 1: Keyboard/ }));
    await screen.findByRole("button", { name: "Copy" });
    const colour = screen.getByRole("combobox", { name: "Tile colour" });
    const tryPanel = screen.getByRole("button", { name: "Try it" });
    fireEvent.change(colour, { target: { value: "" } });
    expect(tryPanel).toBeDisabled();
    fireEvent.change(colour, { target: { value: "green" } });
    expect(tryPanel).toBeEnabled();
    expect(screen.getByRole("button", { name: "Export panel" })).toBeEnabled();
    fireEvent.click(screen.getByRole("button", { name: "All panels" }));
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("gives a tile a colour, shows it on the picture and takes it away again", async () => {
    const { onSave } = mount();
    fireEvent.click(screen.getByRole("button", { name: /Row 1, tile 1: Keyboard/ }));
    const colour = screen.getByRole("combobox", { name: "Tile colour" });
    expect(colour).toHaveValue("");
    expect(within(colour).getAllByRole("option").map((option) => option.textContent)).toEqual(["Default", "Red", "Orange", "Yellow", "Green", "Blue", "Purple", "Pink", "Grey"]);
    fireEvent.change(colour, { target: { value: "green" } });
    const tile = screen.getByRole("button", { name: /Row 1, tile 1: Keyboard, .*, green$/ });
    expect(tile).toHaveAttribute("data-color", "green");
    expect(tile).toHaveStyle({ background: "#1e703c", color: "#ffffff" });
    fireEvent.click(screen.getByRole("button", { name: "Save panel" }));
    await waitFor(() => expect(onSave).toHaveBeenCalled());
    expect(onSave.mock.calls[0][0].rows[0][0]).toEqual({ label: "Keyboard", action: { type: "openPanel", panel: "keyboard" }, span: 1, color: "green" });
    expect(onSave.mock.calls[0][0].rows[0][1]).not.toHaveProperty("color");
    // Default leaves the colour out of the tile, so the panel is as it was and there is nothing to save.
    fireEvent.change(colour, { target: { value: "" } });
    expect(screen.getByRole("button", { name: /Row 1, tile 1: Keyboard/ })).not.toHaveAttribute("data-color");
    expect(screen.getByRole("button", { name: "Save panel" })).toBeDisabled();
  });
});
