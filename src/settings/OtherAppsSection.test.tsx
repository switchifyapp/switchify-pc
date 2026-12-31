import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { api, browserState } from "../api";
import { showNoteDetail } from "../test-utils";
import type { AppSettings, CommandLineToolView } from "../types";
import { assistantSetupGuideUrl, assistantSetupMessage, OtherAppsSection } from "./OtherAppsSection";

function start(tool: CommandLineToolView, platform: "windows" | "macos" = "windows", settings: AppSettings = browserState.settings) {
  vi.spyOn(api, "getCommandLineTool").mockResolvedValue(tool);
  const update = vi.fn();
  render(<OtherAppsSection settings={settings} update={update} platform={platform} />);
  return update;
}

describe("OtherAppsSection", () => {
  afterEach(() => { cleanup(); vi.restoreAllMocks(); });

  it("copies the setup message only when asked and leaves the permission off", async () => {
    const copy = vi.spyOn(api, "copyText").mockResolvedValue();
    const install = vi.spyOn(api, "setCommandLineTool");
    const update = start({ included: true, installed: "no", folder: null, reachable: true });
    await screen.findByRole("button", { name: "Add to PATH" });
    expect(screen.getByRole("textbox", { name: "Message for your assistant" })).toHaveValue(assistantSetupMessage);
    expect(copy).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Copy setup message" }));
    expect(copy).toHaveBeenCalledWith(assistantSetupMessage);
    expect(await screen.findByRole("status")).toHaveTextContent("Copied. Paste the message into your assistant.");
    expect(update).not.toHaveBeenCalled();
    expect(install).not.toHaveBeenCalled();
    expect(screen.getByRole("checkbox", { name: "Let other apps edit my panels" })).not.toBeChecked();
    expect(screen.getByRole("link", { name: "Read the assistant setup guide" })).toHaveAttribute("href", "https://pc.theswitchify.app/using/other-apps/");
  });

  it("opens the guide explicitly and allows retry after a browser failure", async () => {
    const open = vi.spyOn(api, "openUrl").mockRejectedValueOnce(new Error("unavailable")).mockResolvedValueOnce();
    start({ included: true, installed: "byApp", folder: null, reachable: true });
    expect(open).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("link", { name: "Read the assistant setup guide" }));
    expect(open).toHaveBeenCalledWith(assistantSetupGuideUrl);
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not open the link");
    fireEvent.click(screen.getByRole("link", { name: "Read the assistant setup guide" }));
    await waitFor(() => expect(screen.queryByRole("alert")).not.toBeInTheDocument());
    expect(open).toHaveBeenCalledTimes(2);
  });

  it("keeps the message available after a clipboard failure and allows retry", async () => {
    vi.spyOn(api, "copyText").mockRejectedValueOnce(new Error("unavailable")).mockResolvedValueOnce();
    start({ included: true, installed: "byApp", folder: null, reachable: true }, "macos");
    fireEvent.click(screen.getByRole("button", { name: "Copy setup message" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not copy the message");
    expect(screen.getByRole("textbox", { name: "Message for your assistant" })).toHaveValue(assistantSetupMessage);
    fireEvent.click(screen.getByRole("button", { name: "Copy setup message" }));
    expect(await screen.findByRole("status")).toHaveTextContent("Copied.");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("is off until the user turns it on, and says what turning it on allows", async () => {
    const update = start({ included: true, installed: "no", folder: "C:\Program Files\Switchify PC", reachable: true });
    const toggle = screen.getByRole("checkbox", { name: "Let other apps edit my panels" });
    expect(toggle).not.toBeChecked();
    expect(toggle).toHaveAccessibleDescription("Other apps can change panels and abbreviations, and pause switch listening.");
    showNoteDetail("other apps editing panels");
    expect(screen.getByText(/delete them and rearrange the built-in menus.*Choose Resume listening/)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "See everything other apps can do" })).toHaveAttribute("href", assistantSetupGuideUrl);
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
    await screen.findByText("The Switchify PC folder is already on your PATH.");
    showNoteDetail("the command-line tool");
    expect(screen.getByText(/Switchify PC didn't add it, so it leaves it there/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /PATH/ })).not.toBeInTheDocument();
  });

  it("uses a link in ~/.local/bin on a Mac and says how to reach it", async () => {
    start({ included: true, installed: "byApp", folder: "/Users/me/.local/bin", reachable: true }, "macos");
    await screen.findByRole("button", { name: "Remove the link" });
    showNoteDetail("the command-line tool");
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
