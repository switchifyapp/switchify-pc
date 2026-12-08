import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { browserState } from "../api";
import { LicenceSection } from "./LicenceSection";
import type { LicenceView } from "../types";
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));
import { invoke } from "@tauri-apps/api/core";
const licensed: LicenceView = { configured: true, status: "licensed", daysRemaining: 0, licenceId: "id", message: "Licensed offline.", storageWarning: false };
afterEach(() => { cleanup(); vi.clearAllMocks(); });
it("offers no key entry while a licence is active, only removal", () => {
  render(<LicenceSection state={{ ...browserState, licence: licensed }} />);
  expect(screen.getByText("Licensed offline.")).toBeInTheDocument();
  expect(screen.queryByLabelText("Licence key")).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Paste and activate" })).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Import licence file" })).not.toBeInTheDocument();
  expect(screen.queryByText("Use a different key")).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Remove licence from this computer" })).toBeInTheDocument();
});
it("keeps the trial notice visible when a key is rejected", async () => {
  vi.mocked(invoke).mockRejectedValue("This licence key is invalid.");
  render(<LicenceSection state={{ ...browserState, licence: { ...licensed, status: "expired", licenceId: null, message: "Trial ended." } }} />);
  fireEvent.change(screen.getByLabelText("Licence key"), { target: { value: "invalid-key" } });
  fireEvent.click(screen.getByRole("button", { name: "Activate key" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("This licence key is invalid.");
  expect(screen.getByText("Trial ended.")).toBeInTheDocument();
});
it("only removes a licence after the local confirmation", async () => {
  vi.mocked(invoke).mockResolvedValue({ ...licensed, status: "expired", licenceId: null, message: "Trial ended." });
  render(<LicenceSection state={{ ...browserState, licence: licensed }} />);
  fireEvent.click(screen.getByRole("button", { name: "Remove licence from this computer" }));
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Remove key" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("remove_licence"));
  expect(await screen.findByText("Trial ended.")).toBeInTheDocument();
});
it("does not read the clipboard until Paste and activate is selected", async () => {
  vi.mocked(invoke).mockResolvedValue(licensed);
  render(<LicenceSection state={{ ...browserState, licence: { ...licensed, status: "expired", licenceId: null } }} />);
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Paste and activate" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("paste_licence"));
});

it("opens the file picker from a button and activates the chosen file", async () => {
  vi.mocked(invoke).mockResolvedValue(licensed);
  render(<LicenceSection state={{ ...browserState, licence: { ...licensed, status: "expired", licenceId: null } }} />);
  const input = screen.getByLabelText("Licence file");
  const pickFile = vi.spyOn(input, "click");
  fireEvent.click(screen.getByRole("button", { name: "Import licence file" }));
  expect(pickFile).toHaveBeenCalledOnce();
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.change(input, { target: { files: [{ size: 32, text: async () => "test-file-key" }] } });
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("redeem_licence", { key: "test-file-key" }));
});

it("pauses recovery scanning while a keyboard user enters a key", async () => {
  vi.useFakeTimers();
  Object.defineProperty(window, "__TAURI_INTERNALS__", { value: {}, configurable: true });
  try {
    render(<LicenceSection state={{ ...browserState, licence: { ...licensed, status: "expired" } }} />);
    await act(async () => { vi.advanceTimersByTime(1500); });
    expect(screen.getByRole("button", { name: "Check licence now" })).toHaveFocus();
    const field = screen.getByLabelText("Licence key");
    act(() => field.focus());
    await act(async () => { vi.advanceTimersByTime(3000); });
    expect(field).toHaveFocus();
    expect(invoke).toHaveBeenCalledWith("set_licence_recovery", { active: false });
    fireEvent.change(field, { target: { value: "a manually entered key" } });
    fireEvent.click(screen.getByRole("button", { name: "Resume automatic button scanning" }));
    // Scanning starts again from the top: Check licence now, the note's More about, then Activate key.
    await act(async () => { vi.advanceTimersByTime(3000); });
    expect(screen.getByRole("button", { name: "More about choosing buttons with a switch" })).toHaveFocus();
    await act(async () => { vi.advanceTimersByTime(1500); });
    expect(screen.getByRole("button", { name: "Activate key" })).toHaveFocus();
    expect(field).toHaveValue("a manually entered key");
  } finally {
    cleanup();
    Reflect.deleteProperty(window, "__TAURI_INTERNALS__");
    vi.useRealTimers();
  }
});

it("checks an expired offline allowance through the recovery page", async () => {
  vi.mocked(invoke).mockResolvedValue({ ...licensed, offlineDaysRemaining: 30, locked: false });
  render(<LicenceSection state={{ ...browserState, licence: { ...licensed, status: "lease_expired", locked: true, message: "Connect to check your licence." } }} />);
  fireEvent.click(screen.getByRole("button", { name: "Check licence now" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("check_licence"));
  expect(await screen.findByText("Offline allowance: 30 days remaining.")).toBeInTheDocument();
});

it("requires explicit confirmation before replacing another computer", async () => {
  vi.mocked(invoke).mockResolvedValue({ ...licensed, canTransfer: false });
  render(<LicenceSection state={{ ...browserState, licence: { ...licensed, status: "trial", canTransfer: true } }} />);
  fireEvent.click(screen.getByRole("button", { name: "Move licence here" }));
  expect(invoke).not.toHaveBeenCalled();
  expect(screen.getByText(/previous computer loses access/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Confirm move" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("transfer_licence"));
});
