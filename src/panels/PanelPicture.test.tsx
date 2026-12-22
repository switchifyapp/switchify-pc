import { render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { PanelPicture, picturePalette } from "./PanelPicture";
import type { CustomPanel, PictureCell } from "../types";

const panel: CustomPanel = {
  id: "greetings",
  version: 1,
  name: "Greetings",
  description: "",
  rows: [
    [
      { label: "Copy", action: { type: "command", command: "copy" }, span: 1 },
      { label: "Hello", action: { type: "text", text: "Hello there" }, span: 2 },
    ],
    [{ label: "Back", action: { type: "back" }, span: 1 }],
  ],
};

describe("PanelPicture", () => {
  afterEach(() => { delete (window as { matchMedia?: unknown }).matchMedia; });

  it("draws every row and tile with its span and style", () => {
    render(<PanelPicture panel={panel} theme="dark" />);
    const picture = screen.getByRole("img", { name: "Picture of Greetings: Copy, Hello; Back" });
    const hello = within(picture).getByText("Hello");
    expect(hello).toHaveStyle({ flexGrow: 2 });
    expect(within(picture).getByText("Copy")).toHaveStyle({ flexGrow: 1 });
    expect(within(picture).getByText("Back")).toHaveAttribute("data-toolbar", "true");
    expect(hello).not.toHaveAttribute("data-toolbar");
    // The band names the panel, as the scanned panel's band does.
    expect(within(picture).getByText("Greetings")).toBeInTheDocument();
    expect(picture.querySelector(".panel-picture-band")).not.toHaveAttribute("data-color");
  });

  it("draws the band in a built-in panel's colour", () => {
    render(<PanelPicture panel={{ ...panel, name: "Editing" }} theme="light" accent="orange" />);
    const band = screen.getByText("Editing").parentElement!;
    expect(band).toHaveAttribute("data-color", "orange");
    expect(band).toHaveStyle({ background: picturePalette("light").tiles.orange });
  });

  it("draws a coloured tile in the panel theme's shade of its colour", () => {
    const coloured: CustomPanel = { ...panel, rows: [[{ ...panel.rows[0][0], color: "green" }, panel.rows[0][1]], [{ ...panel.rows[1][0], color: "red" }]] };
    const { unmount } = render(<PanelPicture panel={coloured} theme="dark" />);
    expect(screen.getByText("Copy")).toHaveStyle({ background: picturePalette("dark").tiles.green });
    expect(screen.getByText("Copy")).toHaveAttribute("data-color", "green");
    // A colour replaces the toolbar face of a way out; an uncoloured tile keeps its usual face.
    expect(screen.getByText("Back")).toHaveStyle({ background: picturePalette("dark").tiles.red });
    expect(screen.getByText("Hello")).toHaveStyle({ background: picturePalette("dark").utility });
    expect(screen.getByText("Hello")).not.toHaveAttribute("data-color");
    unmount();
    render(<PanelPicture panel={coloured} theme="light" />);
    expect(screen.getByText("Copy")).toHaveStyle({ background: picturePalette("light").tiles.green });
    expect(picturePalette("light").tiles.green).not.toBe(picturePalette("dark").tiles.green);
  });

  it("fills the current page's key with the panel's colour, or grey without one", () => {
    const fixed: PictureCell[][] = [[{ label: "Close", weight: 1 }, { label: "Letters", weight: 1, page: "current" }, { label: "Symbols", weight: 1, page: "other" }]];
    const { rerender } = render(<PanelPicture panel={panel} fixed={fixed} theme="dark" accent="blue" />);
    const { tiles, utility } = picturePalette("dark");
    expect(screen.getByText("Letters")).toHaveStyle({ background: tiles.blue });
    expect(screen.getByText("Symbols")).toHaveStyle({ background: utility });
    expect(screen.getByText("Close")).not.toHaveAttribute("data-page");
    rerender(<PanelPicture panel={panel} fixed={fixed} theme="dark" />);
    expect(screen.getByText("Letters")).toHaveStyle({ background: tiles.grey });
  });

  it("draws a native panel's keys faintly before the rows added below them", () => {
    const fixed = [[{ label: "q", weight: 1 }], [{ label: "Space", weight: 4 }]];
    render(<PanelPicture panel={panel} fixed={fixed} theme="dark" />);
    const picture = screen.getByRole("img", { name: "Picture of Greetings: its keys, then Copy, Hello; Back" });
    const space = within(picture).getByText("Space");
    expect(space).toHaveAttribute("data-fixed", "true");
    expect(space).toHaveStyle({ flexGrow: 4 });
    expect(within(picture).getByText("Hello")).not.toHaveAttribute("data-fixed");
    // The rows sit above the last row of keys, as they do on the panel.
    expect(within(picture).getByText("q").compareDocumentPosition(within(picture).getByText("Copy")) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(within(picture).getByText("Back").compareDocumentPosition(space) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    render(<PanelPicture panel={{ ...panel, rows: [] }} fixed={fixed} theme="dark" />);
    expect(screen.getByRole("img", { name: "Picture of Greetings: its keys only" })).toBeInTheDocument();
  });

  it("draws columns beside the keys, from the top, with lines added for a long column", () => {
    const fixed = [[{ label: "q", weight: 1 }], [{ label: "Space", weight: 4 }]];
    const tile = (label: string) => ({ label, action: { type: "text", text: label } as const, span: 1 });
    const columns = [[tile("A"), tile("B"), tile("C"), tile("D"), tile("E")], [{ ...tile("Wide"), span: 2 }]];
    render(<PanelPicture panel={panel} fixed={fixed} columns={columns} theme="dark" />);
    const picture = screen.getByRole("img", { name: "Picture of Greetings: its keys, then Copy, Hello; Back; columns: A, B, C, D, E; Wide" });
    const rows = picture.querySelectorAll(".panel-picture-row");
    // Two rows of keys and two of tiles, then a fifth line for E.
    expect(rows).toHaveLength(5);
    expect(within(rows[0] as HTMLElement).getByText("A")).toHaveAttribute("data-column", "1");
    expect(within(rows[0] as HTMLElement).getByText("Wide")).toHaveAttribute("data-column", "2");
    expect(within(rows[4] as HTMLElement).getByText("E")).toBeInTheDocument();
    // The second column keeps its width where it has no tile.
    expect(rows[1].querySelectorAll(".panel-picture-spacer")).toHaveLength(1);
  });

  it("draws the user's tiles with the editor's buttons and tools when editing", () => {
    const tile = (label: string) => ({ label, action: { type: "text", text: label } as const, span: 1 });
    render(<PanelPicture panel={panel} columns={[[tile("A")]]} theme="dark" editing={{
      tile: (cell, place) => <button type="button">{place.column ? "column" : "row"} {place.row + 1}.{place.cell + 1} {cell.label}</button>,
      rowTools: (row) => <button type="button">tools for row {row + 1}</button>,
      columnTools: (column) => <button type="button">tools for column {column + 1}</button>,
      rowEnd: () => null, columnEnd: () => null, newRow: null, newColumn: null,
    }} />);
    const group = screen.getByRole("group", { name: "Greetings as it will scan: Copy, Hello; Back; columns: A" });
    expect(within(group).getByRole("button", { name: "row 1.2 Hello" })).toBeInTheDocument();
    expect(within(group).getByRole("button", { name: "column 1.1 A" })).toBeInTheDocument();
    expect(within(screen.getByRole("group", { name: "Row 2" })).getByRole("button", { name: "row 2.1 Back" })).toBeInTheDocument();
    expect(within(group).getByRole("button", { name: "tools for row 2" })).toBeInTheDocument();
    expect(within(group).getByRole("button", { name: "tools for column 1" })).toBeInTheDocument();
    expect(screen.queryByRole("img")).not.toBeInTheDocument();
    // A native panel's keys are scenery while editing: not read out one by one.
    render(<PanelPicture panel={panel} fixed={[[{ label: "q", weight: 1 }]]} theme="dark" editing={{ tile: () => null, rowTools: () => null, columnTools: () => null, rowEnd: () => null, columnEnd: () => null, newRow: null, newColumn: null }} />);
    expect(screen.getByText("q")).toHaveAttribute("aria-hidden", "true");
  });

  it("draws a + wherever a tile can be created, a new row where it will land", () => {
    const tile = (label: string) => ({ label, action: { type: "text", text: label } as const, span: 1 });
    const { container } = render(<PanelPicture panel={{ ...panel, rows: [[tile("R")]] }} fixed={[[{ label: "q", weight: 1 }], [{ label: "z", weight: 1 }]]} columns={[[tile("A")]]} theme="dark" editing={{
      tile: (cell) => <button type="button">{cell.label}</button>,
      rowTools: () => null, columnTools: () => null,
      rowEnd: (row) => <button type="button">end of row {row + 1}</button>,
      columnEnd: (column) => <button type="button">end of column {column + 1}</button>,
      newRow: <button type="button">new row</button>,
      newColumn: <button type="button">new column</button>,
    }} />);
    const rows = [...container.querySelectorAll(".panel-picture-row")] as HTMLElement[];
    // The keys, the user's row, the new row, then the last row of keys.
    expect(rows.map((row) => row.textContent)).toEqual(["qAnew column", "Rend of row 1end of column 1", "new row", "z"]);
  });

  it("follows the chosen panel theme, or the computer when set to system", () => {
    expect(picturePalette("dark").panel).toBe("#141820");
    expect(picturePalette("light").panel).toBe("#f0f2f6");
    window.matchMedia = vi.fn().mockImplementation((query: string) => ({ matches: query === "(prefers-color-scheme: light)" })) as unknown as typeof window.matchMedia;
    expect(picturePalette("system").panel).toBe("#f0f2f6");
    expect(picturePalette(undefined).panel).toBe("#f0f2f6");
  });
});
