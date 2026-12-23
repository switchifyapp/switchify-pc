import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { api } from "../api";
import type { Abbreviation, AbbreviationAction, AbbreviationResult } from "../types";
import { Abbreviations } from "./Abbreviations";

afterEach(() => { cleanup(); vi.restoreAllMocks(); });

const limits = { maxEntries: 10, maxText: 40, maxShortcut: 32 };

/** A stand-in for the saved list that answers as the backend does: a list returns everything, a change returns the saved entry. */
function savedList(...initial: Abbreviation[]) {
  let entries = initial;
  let version = Math.max(0, ...initial.map((entry) => entry.version));
  const manage = vi.spyOn(api, "manageAbbreviations").mockImplementation(async (action: AbbreviationAction): Promise<AbbreviationResult> => {
    if (action.kind === "list") return { entries, limits };
    const kept = action.kind === "create" ? entries : entries.filter((entry) => entry.shortcut !== action.shortcut);
    const current = action.kind === "create" ? undefined : entries.find((entry) => entry.shortcut === action.shortcut);
    if (action.kind !== "create" && !current) throw "No abbreviation has that shortcut.";
    if (action.kind !== "create" && current?.version !== action.ifVersion) throw "That abbreviation already exists or has changed. Reload the list before editing.";
    if (action.kind === "delete") { entries = kept; return { entries: [], limits }; }
    const saved = { shortcut: (action.kind === "update" ? action.newShortcut : action.shortcut).toLowerCase(), text: action.text, version: ++version };
    entries = [...kept, saved];
    return { entries: [saved], limits };
  });
  return { manage, changeElsewhere: (next: Abbreviation[]) => { entries = next; } };
}

async function openManager() {
  render(<Abbreviations disabled={false} />);
  fireEvent.click(screen.getByRole("button", { name: "Manage abbreviations" }));
  return within(await screen.findByRole("region", { name: "Add an abbreviation" }));
}
const fill = (container: ReturnType<typeof within>, name: string, value: string) => fireEvent.change(container.getByRole("textbox", { name }), { target: { value } });
const row = (name: string | RegExp) => screen.findByRole("button", { name });

it("adds several abbreviations in a row without leaving the dialog", async () => {
  const { manage } = savedList();
  const add = await openManager();
  expect(screen.getByRole("heading", { name: "No abbreviations yet" })).toBeInTheDocument();
  // Browsers truncate pasted text before React sees it if maxlength is set.
  expect(add.getByRole("textbox", { name: "Shortcut" })).not.toHaveAttribute("maxlength");
  fill(add, "Shortcut", " BRB ");
  fill(add, "Full text", "Be right back");
  fireEvent.click(add.getByRole("button", { name: "Add abbreviation" }));
  expect(await row("Edit brb Be right back")).toBeInTheDocument();
  expect(manage).toHaveBeenCalledWith({ kind: "create", shortcut: "BRB", text: "Be right back" });
  expect(screen.getByText("Added brb.")).toHaveAttribute("role", "status");
  expect(add.getByRole("textbox", { name: "Shortcut" })).toHaveValue("");
  expect(add.getByRole("textbox", { name: "Full text" })).toHaveValue("");
  expect(screen.getByText("1 of 10 saved")).toBeInTheDocument();
  // The list was loaded once. Saving did not load it again.
  expect(manage.mock.calls.filter(([action]) => action.kind === "list")).toHaveLength(1);
});

it("says what is wrong with a field instead of saving it", async () => {
  const { manage } = savedList({ shortcut: "omw", text: "On my way", version: 1 });
  const add = await openManager();
  const shortcut = add.getByRole("textbox", { name: "Shortcut" });
  const button = add.getByRole("button", { name: "Add abbreviation" });
  button.focus();
  fireEvent.click(button);
  expect(shortcut).toHaveAccessibleDescription(/Enter a shortcut\./);
  // Focus stays on the button: moving it into a text box would pause switches.
  expect(button).toHaveFocus();
  const text = add.getByRole("textbox", { name: "Full text" });
  text.focus();
  fireEvent.submit(text);
  expect(shortcut).toHaveFocus();
  expect(add.getByRole("textbox", { name: "Full text" })).toHaveAccessibleDescription(/Enter the full text\./);
  for (const [typed, problem] of [["two words", /letters \(A-Z\) and digits only/], ["x".repeat(33), /32 characters or fewer/], ["OMW", /omw is already saved/]] as const) {
    fill(add, "Shortcut", typed);
    expect(shortcut).toHaveAccessibleDescription(problem);
  }
  fill(add, "Full text", "x".repeat(41));
  expect(text).toHaveAccessibleDescription(/40 characters or fewer\./);
  fill(add, "Full text", "Be\tright back");
  expect(text).toHaveAccessibleDescription(/a tab or another hidden character/);
  fireEvent.click(add.getByRole("button", { name: "Add abbreviation" }));
  expect(manage).toHaveBeenCalledTimes(1);
});

it("edits and deletes an abbreviation in its place in the list", async () => {
  const { manage } = savedList({ shortcut: "brb", text: "Be right back", version: 1 }, { shortcut: "ty", text: "Thank you", version: 2 });
  await openManager();
  fireEvent.click(await row("Edit brb Be right back"));
  const editor = within(screen.getByRole("group", { name: "Edit brb" }));
  expect(screen.getByRole("group", { name: "Edit brb" })).toHaveFocus();
  fill(editor, "Shortcut", "omw");
  fill(editor, "Full text", "On my way");
  fireEvent.click(editor.getByRole("button", { name: "Save" }));
  const renamed = await row("Edit omw On my way");
  expect(manage).toHaveBeenCalledWith({ kind: "update", shortcut: "brb", newShortcut: "omw", text: "On my way", ifVersion: 1 });
  expect(renamed).toHaveFocus();
  expect(screen.queryByRole("group")).not.toBeInTheDocument();

  fireEvent.click(renamed);
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(await row("Edit omw On my way")).toHaveFocus();

  fireEvent.click(await row("Edit omw On my way"));
  fireEvent.click(screen.getByRole("button", { name: "Delete" }));
  fireEvent.click(within(screen.getByRole("alertdialog", { name: "Delete omw?" })).getByRole("button", { name: "Delete abbreviation" }));
  await waitFor(() => expect(screen.queryByRole("button", { name: /omw On my way/ })).not.toBeInTheDocument());
  expect(manage).toHaveBeenCalledWith({ kind: "delete", shortcut: "omw", ifVersion: 3 });
  expect(screen.getByText("Deleted omw.")).toBeInTheDocument();
  await waitFor(() => expect(screen.getByRole("button", { name: "Edit ty Thank you" })).toHaveFocus());
});

it("shows the latest list when an abbreviation was changed somewhere else", async () => {
  const { manage, changeElsewhere } = savedList({ shortcut: "brb", text: "Be right back", version: 1 });
  await openManager();
  fireEvent.click(await row("Edit brb Be right back"));
  changeElsewhere([{ shortcut: "brb", text: "Back soon", version: 5 }]);
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await row("Edit brb Back soon")).toBeInTheDocument();
  expect(screen.getByText(/brb was changed somewhere else/)).toBeInTheDocument();
  expect(screen.queryByRole("group")).not.toBeInTheDocument();

  changeElsewhere([{ shortcut: "ty", text: "Thank you", version: 6 }]);
  fireEvent.focus(window);
  expect(await row("Edit ty Thank you")).toBeInTheDocument();
  expect(manage).not.toHaveBeenCalledWith(expect.objectContaining({ kind: "delete" }));
});

it("closes the open row on Escape before the dialog, and drops a confirmation whose abbreviation has gone", async () => {
  const { changeElsewhere } = savedList({ shortcut: "brb", text: "Be right back", version: 1 }, { shortcut: "ty", text: "Thank you", version: 2 });
  await openManager();
  fireEvent.click(await row("Edit brb Be right back"));
  fireEvent.keyDown(screen.getByRole("group", { name: "Edit brb" }), { key: "Escape" });
  expect(await row("Edit brb Be right back")).toHaveFocus();
  expect(screen.getByRole("dialog", { name: "Abbreviations" })).toBeInTheDocument();

  fireEvent.click(await row("Edit brb Be right back"));
  fireEvent.click(screen.getByRole("button", { name: "Delete" }));
  expect(screen.getByRole("alertdialog", { name: "Delete brb?" })).toBeInTheDocument();
  changeElsewhere([{ shortcut: "ty", text: "Thank you", version: 2 }]);
  fireEvent.focus(window);
  await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
  fireEvent.click(await row("Edit ty Thank you"));
  expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();

  fireEvent.keyDown(screen.getByRole("group", { name: "Edit ty" }), { key: "Escape" });
  fireEvent.keyDown(screen.getByRole("dialog", { name: "Abbreviations" }), { key: "Escape" });
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
});

it("says so when a delete finds the abbreviation already gone, and shows a refusal in the form", async () => {
  const { manage, changeElsewhere } = savedList({ shortcut: "brb", text: "Be right back", version: 1 }, { shortcut: "ty", text: "Thank you", version: 2 });
  const add = await openManager();
  fireEvent.click(await row("Edit brb Be right back"));
  fireEvent.click(screen.getByRole("button", { name: "Delete" }));
  changeElsewhere([{ shortcut: "ty", text: "Thank you", version: 2 }]);
  fireEvent.click(screen.getByRole("button", { name: "Delete abbreviation" }));
  expect(await screen.findByText("brb is no longer in the list. No abbreviation has that shortcut.")).toBeInTheDocument();
  expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();

  manage.mockRejectedValueOnce("Switchify PC could not read or save your abbreviations.");
  fill(add, "Shortcut", "omw");
  fill(add, "Full text", "On my way");
  fireEvent.click(add.getByRole("button", { name: "Add abbreviation" }));
  expect(await add.findByRole("alert")).toHaveTextContent("could not read or save");
  expect(add.getByRole("textbox", { name: "Shortcut" })).toHaveValue("omw");
  fill(add, "Full text", "On my way!");
  expect(add.queryByRole("alert")).not.toBeInTheDocument();
});

it("stops offering to add once the list is full", async () => {
  savedList(...Array.from({ length: limits.maxEntries }, (_, index) => ({ shortcut: `s${index}`, text: "Hello", version: index + 1 })));
  render(<Abbreviations disabled={false} />);
  fireEvent.click(screen.getByRole("button", { name: "Manage abbreviations" }));
  expect(await screen.findByText("You have saved all 10 abbreviations. Delete one to add another.")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Add abbreviation" })).not.toBeInTheDocument();
});

it("finds an abbreviation in a long list by its shortcut or its text", async () => {
  savedList(...["a", "b", "c", "d", "e", "f"].map((shortcut, index) => ({ shortcut, text: `Phrase ${shortcut}`, version: index + 1 })), { shortcut: "omw", text: "On my way", version: 7 });
  await openManager();
  const search = await screen.findByRole("searchbox", { name: "Search abbreviations" });
  fireEvent.change(search, { target: { value: "MY WAY" } });
  expect(screen.getAllByRole("listitem")).toHaveLength(1);
  expect(screen.getByRole("button", { name: "Edit omw On my way" })).toBeInTheDocument();
  fireEvent.change(search, { target: { value: "zzz" } });
  expect(screen.getByText("No abbreviation matches “zzz”.")).toBeInTheDocument();

  // Adding something the search does not match clears the search, so the new row is in view.
  const add = within(screen.getByRole("region", { name: "Add an abbreviation" }));
  fill(add, "Shortcut", "gm");
  fill(add, "Full text", "Good morning");
  fireEvent.click(add.getByRole("button", { name: "Add abbreviation" }));
  expect(await row("Edit gm Good morning")).toBeInTheDocument();
  expect(search).toHaveValue("");
  fireEvent.click(await row("Edit gm Good morning"));
  fireEvent.click(screen.getByRole("button", { name: "Delete" }));
  fireEvent.click(screen.getByRole("button", { name: "Delete abbreviation" }));
  await waitFor(() => expect(screen.getAllByRole("listitem")).toHaveLength(7));

  // A row that is open stays while searching, and the search stops applying once its box has gone.
  fireEvent.change(search, { target: { value: "omw" } });
  fireEvent.click(screen.getByRole("button", { name: "Edit omw On my way" }));
  fireEvent.change(search, { target: { value: "zzz" } });
  expect(screen.getByRole("group", { name: "Edit omw" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Delete" }));
  fireEvent.click(screen.getByRole("button", { name: "Delete abbreviation" }));
  await waitFor(() => expect(screen.getAllByRole("listitem")).toHaveLength(6));
  expect(screen.queryByRole("searchbox")).not.toBeInTheDocument();

  // The box comes back empty, so the row just added is in view.
  fill(add, "Shortcut", "ty");
  fill(add, "Full text", "Thank you");
  fireEvent.click(add.getByRole("button", { name: "Add abbreviation" }));
  expect(await row("Edit ty Thank you")).toBeInTheDocument();
  expect(screen.getByRole("searchbox", { name: "Search abbreviations" })).toHaveValue("");
});

it("leaves another row open when an earlier save finishes late", async () => {
  const { manage } = savedList({ shortcut: "brb", text: "Be right back", version: 1 }, { shortcut: "ty", text: "Thank you", version: 2 });
  await openManager();
  fireEvent.click(await row("Edit brb Be right back"));
  let finish = () => {};
  manage.mockImplementationOnce(() => new Promise((resolve) => { finish = () => resolve({ entries: [{ shortcut: "brb", text: "Back soon", version: 3 }], limits }); }));
  fill(within(screen.getByRole("group", { name: "Edit brb" })), "Full text", "Back soon");
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  fireEvent.click(screen.getByRole("button", { name: "Edit ty Thank you" }));
  finish();
  expect(await row("Edit brb Back soon")).toBeInTheDocument();
  expect(screen.getByRole("group", { name: "Edit ty" })).toBeInTheDocument();
});

it("offers to reload when the list cannot be read", async () => {
  const manage = vi.spyOn(api, "manageAbbreviations").mockRejectedValueOnce("Switchify PC could not read or save your abbreviations.").mockResolvedValue({ entries: [], limits });
  render(<Abbreviations disabled={false} />);
  fireEvent.click(screen.getByRole("button", { name: "Manage abbreviations" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("could not read or save");
  fireEvent.click(screen.getByRole("button", { name: "Reload list" }));
  expect(await screen.findByRole("heading", { name: "No abbreviations yet" })).toBeInTheDocument();
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  expect(manage).toHaveBeenCalledTimes(2);
});
