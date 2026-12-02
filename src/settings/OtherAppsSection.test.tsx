import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { api, browserState } from "../api";
import type { AppSettings, CommandLineToolView } from "../types";
import { OtherAppsSection } from "./OtherAppsSection";

function start(tool: CommandLineToolView, platform: "windows" | "macos" = "windows", settings: AppSettings = browserState.settings) {
  vi.spyOn(api, "getCommandLineTool").mockResolvedValue(tool);
  const update = vi.fn();
  render(<OtherAppsSection settings={settings} update={update} platform={platform} />);
  return update;
}

describe("OtherAppsSection", () => {
  afterEach(() => { cleanup(); vi.restoreAllMocks(); });

  it("is off until the user turns it on, and says what turning it on allows", async () => {
    const update = start({ included: true, installed: "no", folder: "C:\Program Files\Switchify PC", reachable: true });
    const toggle = screen.getByRole("checkbox", { name: "Let other apps edit my panels" });
    expect(toggle).not.toBeChecked();
    expect(screen.getByText(/can see your panels and the text on them/)).toBeInTheDocument();
    expect(screen.getByText(/stays on this computer/)).toBeInTheDocument();
    fireEvent.click(toggle);
    expect(update).toHaveBeenCalledWith("otherAppsEditPanels", true);
    await screen.findByRole("button", { name: "Add to PATH" });
  });

  it("shows the setting as on when it is", async () => {
    start({ included: false, installed: "no", folder: null, reachable: true }, "windows", { ...browserState.settings, otherAppsEditPanels: true });
    expect(screen.getByRole("checkbox", { name: "Let other apps edit my panels" })).toBeChecked();
    await screen.findByText("This copy of Switchify PC does not include the command-line tool.");
    expect(screen.queryByRole("button", { name: /PATH/ })).not.toBeInTheDocument();
  });

  it("adds the tool to PATH and takes it away again", async () => {
    start({ included: true, installed: "no", folder: "C:\Program Files\Switchify PC", reachable: true });
    const set = vi.spyOn(api, "setCommandLineTool").mockResolvedValueOnce({ included: true, installed: "byApp", folder: "C:\Program Files\Switchify PC", reachable: true });
    fireEvent.click(await screen.findByRole("button", { name: "Add to PATH" }));
    expect(set).toHaveBeenCalledWith("add");
    await screen.findByText(/Terminals you open from now on can run switchify/);
    set.mockResolvedValueOnce({ included: true, installed: "no", folder: "C:\Program Files\Switchify PC", reachable: true });
    fireEvent.click(screen.getByRole("button", { name: "Remove from PATH" }));
    expect(set).toHaveBeenLastCalledWith("remove");
    await screen.findByRole("button", { name: "Add to PATH" });
  });

  it("leaves a PATH entry the user added for the user to take away", async () => {
    start({ included: true, installed: "outside", folder: "C:\Program Files\Switchify PC", reachable: true });
    await screen.findByText(/already on your PATH, so terminals can run switchify. Switchify PC didn't add it/);
    expect(screen.queryByRole("button", { name: /PATH/ })).not.toBeInTheDocument();
  });

  it("uses a link in ~/.local/bin on a Mac and says how to reach it", async () => {
    start({ included: true, installed: "byApp", folder: "/Users/me/.local/bin", reachable: true }, "macos");
    await screen.findByRole("button", { name: "Remove the link" });
    expect(screen.getByText(/add ~\/.local\/bin to your PATH/)).toBeInTheDocument();
  });

  it("says when other apps can't reach Switchify PC, but only while the setting is on", async () => {
    start({ included: true, installed: "no", folder: null, reachable: false }, "windows", { ...browserState.settings, otherAppsEditPanels: true });
    expect(await screen.findByRole("alert")).toHaveTextContent("Other apps can't reach Switchify PC");
    cleanup();
    start({ included: true, installed: "no", folder: null, reachable: false });
    await screen.findByRole("button", { name: "Add to PATH" });
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("shows why the tool could not be checked", async () => {
    vi.spyOn(api, "getCommandLineTool").mockRejectedValue("Switchify PC could not read your PATH.");
    render(<OtherAppsSection settings={browserState.settings} update={vi.fn()} platform="windows" />);
    expect(await screen.findByRole("alert")).toHaveTextContent("could not read your PATH");
    expect(screen.queryByText(/does not include the command-line tool/)).not.toBeInTheDocument();
    expect(screen.queryByText(/Checking for the command-line tool/)).not.toBeInTheDocument();
  });

  it("shows why the tool could not be added", async () => {
    start({ included: true, installed: "no", folder: "/Users/me/.local/bin", reachable: true }, "macos");
    vi.spyOn(api, "setCommandLineTool").mockRejectedValue("There is already a file called switchify in ~/.local/bin. Move it, then try again.");
    fireEvent.click(await screen.findByRole("button", { name: "Add the link" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("already a file called switchify");
    await waitFor(() => expect(screen.getByRole("button", { name: "Add the link" })).toBeEnabled());
  });
});
