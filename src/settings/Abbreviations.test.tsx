import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { api } from "../api";
import type { Abbreviation } from "../types";
import { Abbreviations } from "./Abbreviations";

afterEach(() => { cleanup(); vi.restoreAllMocks(); });

it("adds, renames and deletes a shortcut with the version shown in the list", async () => {
  const first = { shortcut: "b".repeat(31) + "r", text: "Be right back", version: 1 };
  const second = { shortcut: "omw", text: "On my way", version: 2 };
  const book = (...entries: Abbreviation[]) => ({ entries, limits: { maxEntries: 10, maxText: 40, maxShortcut: first.shortcut.length } });
  const manage = vi.spyOn(api, "manageAbbreviations")
    .mockResolvedValueOnce(book()).mockResolvedValueOnce(book(first)).mockResolvedValueOnce(book(first))
    .mockResolvedValueOnce(book(second)).mockResolvedValueOnce(book(second)).mockResolvedValue(book());
  const click = async (name: string | RegExp) => {
    const button = await screen.findByRole("button", { name });
    await waitFor(() => expect(button).toBeEnabled());
    fireEvent.click(button);
  };
  const fill = (name: string, value: string) => fireEvent.change(screen.getByRole("textbox", { name }), { target: { value } });
  render(<Abbreviations disabled={false} />);
  await click("Manage abbreviations");
  await click("Add abbreviation");
  fill("Full text", first.text);
  const shortcut = screen.getByRole("textbox", { name: "Shortcut" });
  // Browsers truncate pasted text before React sees it if maxlength is set.
  expect(shortcut).not.toHaveAttribute("maxlength");
  fill("Shortcut", first.shortcut + "x");
  expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
  fireEvent.input(shortcut, { inputType: "insertFromPaste", target: { value: ` ${first.shortcut} ` } });
  await click("Save");
  await click(`Edit ${first.shortcut} ${first.text}`);
  expect(manage).toHaveBeenCalledWith({ kind: "create", shortcut: first.shortcut, text: first.text });
  fill("Shortcut", second.shortcut);
  fill("Full text", second.text);
  await click("Save");
  await click(/omw On my way/);
  expect(manage).toHaveBeenCalledWith({ kind: "update", shortcut: first.shortcut, newShortcut: second.shortcut, text: second.text, ifVersion: 1 });
  await click("Delete");
  await click("Delete abbreviation");
  await waitFor(() => expect(screen.queryByRole("button", { name: /omw On my way/ })).not.toBeInTheDocument());
  expect(manage).toHaveBeenCalledWith({ kind: "delete", shortcut: second.shortcut, ifVersion: 2 });
});
