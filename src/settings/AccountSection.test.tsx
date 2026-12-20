import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { api, browserState } from "../api";
import { captureHandler } from "../test-utils";
import type { AccountView, SyncView } from "../types";
import { AccountSection } from "./AccountSection";

const signedOut: AccountView = { available: true, signedIn: false, email: null, googlePending: false, pendingEmail: null, keychainUnavailable: false };
const pending: AccountView = { ...signedOut, pendingEmail: "me@example.com" };
const signedIn: AccountView = { ...signedOut, signedIn: true, email: "me@example.com" };

function pendingAccountAction() {
  let finish: (view: AccountView) => void = () => undefined;
  const promise = new Promise<AccountView>((resolve) => { finish = resolve; });
  return { promise, finish };
}

function start(view: AccountView, sync: SyncView = { status: "upToDate", lastSyncedAt: null, message: null }) {
  vi.spyOn(api, "account").mockResolvedValue(view);
  vi.spyOn(api, "onAccount").mockResolvedValue(() => undefined);
  vi.spyOn(api, "settingsSync").mockResolvedValue(sync);
  vi.spyOn(api, "onSettingsSync").mockResolvedValue(() => undefined);
  render(<AccountSection />);
}

/** The kinds of thing the sync chips say are synced. */
function syncedKinds() {
  return within(screen.getByRole("list", { name: "Syncs:" })).getAllByRole("listitem").map((item) => item.textContent);
}

describe("AccountSection", () => {
  afterEach(() => vi.restoreAllMocks());

  it("signs in with Google and focuses sign out", async () => {
    start(signedOut);
    vi.spyOn(api, "signInWithGoogle").mockResolvedValue(signedIn);
    fireEvent.click(await screen.findByRole("button", { name: "Sign in with Google" }));
    expect(await screen.findByRole("button", { name: "Sign out" })).toHaveFocus();
  });

  it("shows a Google timeout after returning to Account during sign-in", async () => {
    vi.spyOn(api, "account").mockResolvedValue({ ...signedOut, googlePending: true });
    const receive = captureHandler("onAccount");
    render(<AccountSection />);
    await screen.findByRole("button", { name: "Cancel sign-in" });
    receive({ ...signedOut, googleError: "Google sign-in timed out." });
    expect(await screen.findByRole("alert")).toHaveTextContent("Google sign-in timed out.");
  });

  it("can cancel a browser sign-in after reopening Account", async () => {
    start({ ...signedOut, googlePending: true });
    const cancel = vi.spyOn(api, "cancelSignIn").mockResolvedValue(signedOut);
    fireEvent.click(await screen.findByRole("button", { name: "Cancel sign-in" }));
    expect(cancel).toHaveBeenCalledOnce();
    expect(await screen.findByLabelText("Email")).toBeEnabled();
  });

  it("keeps email sign-in available when the browser cannot open", async () => {
    start(signedOut);
    vi.spyOn(api, "signInWithGoogle").mockRejectedValue("Could not open your browser.");
    fireEvent.click(await screen.findByRole("button", { name: "Sign in with Google" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not open your browser.");
    expect(screen.getByLabelText("Email")).toBeEnabled();
  });

  describe("settings sync", () => {
    it("shows when settings last synced and can sync now", async () => {
      start(signedIn, { status: "upToDate", lastSyncedAt: Date.UTC(2026, 9, 5, 12, 0), message: null });
      expect(await screen.findByText(/Settings are up to date. Last synced/)).toBeInTheDocument();
      const now = vi.spyOn(api, "syncSettingsNow").mockResolvedValue({ status: "upToDate", lastSyncedAt: Date.now(), message: null });
      fireEvent.click(screen.getByRole("button", { name: "Sync now" }));
      expect(now).toHaveBeenCalled();
    });

    it("asks which settings to keep and resolves the choice", async () => {
      start(signedIn, { status: "needsChoice", lastSyncedAt: null, message: null });
      expect(await screen.findByText(/different settings. Choose which to keep/)).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Sync now" })).not.toBeInTheDocument();
      const resolve = vi.spyOn(api, "resolveSettingsSync").mockResolvedValue({ status: "upToDate", lastSyncedAt: Date.now(), message: null });
      fireEvent.click(screen.getByRole("button", { name: "Keep this computer's settings" }));
      expect(resolve).toHaveBeenCalledWith("local");
      await waitFor(() => expect(screen.getByRole("button", { name: "Sync now" })).toHaveFocus());
    });

    it("moves focus to the choice when Sync now finds different settings", async () => {
      start(signedIn);
      vi.spyOn(api, "syncSettingsNow").mockResolvedValue({ status: "needsChoice", lastSyncedAt: null, message: null });
      const now = await screen.findByRole("button", { name: "Sync now" });
      now.focus();
      fireEvent.click(now);
      await waitFor(() => expect(screen.getByRole("button", { name: "Use my account's settings" })).toHaveFocus());
    });

    it("can take the account settings instead", async () => {
      start(signedIn, { status: "needsChoice", lastSyncedAt: null, message: null });
      const resolve = vi.spyOn(api, "resolveSettingsSync").mockResolvedValue({ status: "upToDate", lastSyncedAt: Date.now(), message: null });
      fireEvent.click(await screen.findByRole("button", { name: "Use my account's settings" }));
      expect(resolve).toHaveBeenCalledWith("cloud");
    });

    it("shows the backend message for errors and newer app versions", async () => {
      start(signedIn, { status: "updateRequired", lastSyncedAt: null, message: "Your synced settings were saved by a newer Switchify PC." });
      expect(await screen.findByText(/saved by a newer Switchify PC/)).toBeInTheDocument();
    });

    it("announces the sync status only once it is known", async () => {
      vi.spyOn(api, "account").mockResolvedValue(signedIn);
      vi.spyOn(api, "onAccount").mockResolvedValue(() => undefined);
      // Made before render, so resolving it works whether or not the row has
      // asked for the status yet. Its effect can run after the placeholder shows.
      let resolve!: (view: SyncView) => void;
      const known = new Promise<SyncView>((done) => { resolve = done; });
      vi.spyOn(api, "settingsSync").mockReturnValue(known);
      vi.spyOn(api, "onSettingsSync").mockResolvedValue(() => undefined);
      render(<AccountSection />);
      const placeholder = await screen.findByText("Checking settings sync…");
      expect(placeholder).not.toHaveAttribute("role", "status");
      act(() => resolve({ status: "upToDate", lastSyncedAt: null, message: null }));
      expect(await screen.findByText("Settings are up to date.")).toHaveAttribute("role", "status");
    });

    it("follows sync changes from the backend", async () => {
      vi.spyOn(api, "account").mockResolvedValue(signedIn);
      vi.spyOn(api, "onAccount").mockResolvedValue(() => undefined);
      vi.spyOn(api, "settingsSync").mockResolvedValue({ status: "upToDate", lastSyncedAt: null, message: null });
      const receive = captureHandler("onSettingsSync");
      render(<AccountSection />);
      await screen.findByText("Settings are up to date.");
      receive({ status: "error", lastSyncedAt: null, message: "Could not reach Switchify to sync settings." });
      expect(await screen.findByText("Could not reach Switchify to sync settings.")).toBeInTheDocument();
    });

    it("stays in its own row while deletion is confirmed in another", async () => {
      start(signedIn);
      await screen.findByRole("button", { name: "Sync now" });
      fireEvent.click(screen.getByRole("button", { name: "Delete account…" }));
      const confirm = screen.getByRole("group", { name: "Confirm account deletion" });
      expect(within(confirm).getByRole("button", { name: "Delete permanently" })).toBeInTheDocument();
      expect(within(confirm).queryByRole("button", { name: "Sync now" })).not.toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Sync now" })).toBeInTheDocument();
    });
  });

  it("says when accounts are unavailable in this build", async () => {
    start({ ...signedOut, available: false });
    expect(await screen.findByRole("heading", { name: "Accounts are unavailable in this build" })).toBeInTheDocument();
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
  });

  it("requests a code, then signs in with it", async () => {
    start(signedOut);
    const request = vi.spyOn(api, "requestSignInCode").mockResolvedValue(pending);
    const verify = vi.spyOn(api, "verifySignInCode").mockResolvedValue(signedIn);
    const send = await screen.findByRole("button", { name: "Email me a code" });
    expect(send).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(send);
    expect(request).not.toHaveBeenCalled();
    fireEvent.change(screen.getByLabelText("Email"), { target: { value: "me@example.com" } });
    fireEvent.click(send);
    expect(request).toHaveBeenCalledWith("me@example.com");
    const codeField = await screen.findByLabelText("Code from the email");
    await waitFor(() => expect(codeField).toHaveFocus());
    expect(screen.getByRole("status")).toHaveTextContent("We sent a code to me@example.com");
    fireEvent.change(codeField, { target: { value: "123456" } });
    fireEvent.click(screen.getByRole("button", { name: "Sign in" }));
    expect(verify).toHaveBeenCalledWith("123456");
    await waitFor(() => expect(screen.getByRole("button", { name: "Sign out" })).toHaveFocus());
    expect(screen.getByRole("heading", { name: "me@example.com" })).toBeInTheDocument();
    expect(screen.getByText(/^Signed in./)).toHaveTextContent("Signed in.");
  });

  it("shows a wrong-code error and keeps the code form", async () => {
    start(pending);
    vi.spyOn(api, "verifySignInCode").mockRejectedValue("That code is wrong or has expired.");
    fireEvent.change(await screen.findByLabelText("Code from the email"), { target: { value: "000000" } });
    fireEvent.click(screen.getByRole("button", { name: "Sign in" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("That code is wrong or has expired.");
    expect(screen.getByLabelText("Code from the email")).toHaveAttribute("aria-invalid", "true");
  });

  it("can go back to choose a different email", async () => {
    start(pending);
    const cancel = vi.spyOn(api, "cancelSignIn").mockResolvedValue(signedOut);
    fireEvent.click(await screen.findByRole("button", { name: "Use a different email" }));
    expect(cancel).toHaveBeenCalled();
    await waitFor(() => expect(screen.getByLabelText("Email")).toHaveFocus());
  });

  it("signs out", async () => {
    start(signedIn);
    const signOut = vi.spyOn(api, "signOut").mockResolvedValue(signedOut);
    fireEvent.click(await screen.findByRole("button", { name: "Sign out" }));
    expect(signOut).toHaveBeenCalled();
    await waitFor(() => expect(screen.getByLabelText("Email")).toHaveFocus());
  });

  it("asks for confirmation before deleting the account", async () => {
    start(signedIn);
    const remove = vi.spyOn(api, "deleteAccount").mockResolvedValue(signedOut);
    fireEvent.click(await screen.findByRole("button", { name: "Delete account…" }));
    expect(remove).not.toHaveBeenCalled();
    expect(screen.getByText(/deletes your account and its saved settings from every device/)).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("button", { name: "Keep account" })).toHaveFocus());
    fireEvent.click(screen.getByRole("button", { name: "Keep account" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Delete account…" })).toHaveFocus());
    fireEvent.click(screen.getByRole("button", { name: "Delete account…" }));
    fireEvent.click(screen.getByRole("button", { name: "Delete permanently" }));
    expect(remove).toHaveBeenCalled();
    await waitFor(() => expect(screen.getByLabelText("Email")).toHaveFocus());
  });

  it("keeps focus on the field when a request fails, and repeats the same error", async () => {
    start(signedOut);
    vi.spyOn(api, "requestSignInCode").mockRejectedValue("Could not send a sign-in code. Try again.");
    const field = await screen.findByLabelText("Email");
    fireEvent.change(field, { target: { value: "me@example.com" } });
    field.focus();
    fireEvent.submit(field.closest("form")!);
    const first = await screen.findByRole("alert");
    expect(field).toHaveFocus();
    expect(field).not.toBeDisabled();
    fireEvent.submit(field.closest("form")!);
    await waitFor(() => expect(screen.getByRole("alert")).not.toBe(first));
    expect(screen.getByRole("alert")).toHaveTextContent("Could not send a sign-in code.");
  });

  it("ignores repeat presses and keeps focus while a request is running", async () => {
    start(signedOut);
    const { promise, finish } = pendingAccountAction();
    const request = vi.spyOn(api, "requestSignInCode").mockReturnValue(promise);
    const field = await screen.findByLabelText("Email");
    fireEvent.change(field, { target: { value: "me@example.com" } });
    field.focus();
    const send = screen.getByRole("button", { name: "Email me a code" });
    fireEvent.click(send);
    await waitFor(() => expect(send).toHaveAttribute("aria-disabled", "true"));
    expect(field).toHaveFocus();
    expect(field).toHaveAttribute("readonly");
    fireEvent.click(send);
    fireEvent.submit(field.closest("form")!);
    expect(request).toHaveBeenCalledTimes(1);
    finish(pending);
    await waitFor(() => expect(screen.getByLabelText("Code from the email")).toHaveFocus());
  });

  it("never carries a delete confirmation into the next sign-in after a rejected session", async () => {
    vi.spyOn(api, "account").mockResolvedValue(signedIn);
    const receive = captureHandler("onAccount");
    // The backend signs out (and emits) before the command fails.
    vi.spyOn(api, "deleteAccount").mockImplementation(async () => {
      receive(signedOut);
      throw "You were signed out. Sign in again.";
    });
    render(<AccountSection />);
    fireEvent.click(await screen.findByRole("button", { name: "Delete account…" }));
    fireEvent.click(screen.getByRole("button", { name: "Delete permanently" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("You were signed out.");
    await waitFor(() => expect(screen.getByLabelText("Email")).toHaveFocus());
    receive(signedIn);
    expect(await screen.findByRole("button", { name: "Sign out" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Delete permanently" })).not.toBeInTheDocument();
  });

  it("focuses the keychain notice when a request finds the keychain locked", async () => {
    vi.spyOn(api, "account").mockResolvedValue(signedOut);
    const receive = captureHandler("onAccount");
    vi.spyOn(api, "requestSignInCode").mockImplementation(async () => {
      receive({ ...signedOut, keychainUnavailable: true });
      throw "This computer's keychain is unavailable. Unlock it, then try again.";
    });
    render(<AccountSection />);
    const field = await screen.findByLabelText("Email");
    fireEvent.change(field, { target: { value: "me@example.com" } });
    fireEvent.click(screen.getByRole("button", { name: "Email me a code" }));
    await waitFor(() => expect(screen.getByText(/keychain is locked or unavailable/)).toHaveFocus());
  });

  it.each(["event", "Google"])("preserves focus elsewhere on sign-in by %s", async (source) => {
    vi.spyOn(api, "account").mockResolvedValue(signedOut);
    const receive = captureHandler("onAccount");
    vi.spyOn(api, "settingsSync").mockResolvedValue({ status: "upToDate", lastSyncedAt: null, message: null });
    vi.spyOn(api, "onSettingsSync").mockResolvedValue(() => undefined);
    render(<><button>Elsewhere</button><AccountSection /></>);
    await screen.findByLabelText("Email");
    const elsewhere = screen.getByRole("button", { name: "Elsewhere" });
    const completion = pendingAccountAction();
    if (source === "Google") {
      vi.spyOn(api, "signInWithGoogle").mockReturnValue(completion.promise);
      fireEvent.click(screen.getByRole("button", { name: "Sign in with Google" }));
      receive({ ...signedOut, googlePending: true });
      await screen.findByRole("button", { name: "Cancel sign-in" });
    }
    elsewhere.focus();
    if (source === "Google") completion.finish(signedIn);
    else receive(signedIn);
    await screen.findByRole("button", { name: "Sign out" });
    expect(elsewhere).toHaveFocus();
  });

  it("does not move focus when the page opens with a pending code", async () => {
    start(pending);
    const field = await screen.findByLabelText("Code from the email");
    expect(field).not.toHaveFocus();
  });

  it("explains a locked keychain instead of offering sign-in", async () => {
    start({ ...signedOut, keychainUnavailable: true });
    expect(await screen.findByRole("heading", { name: "Can't read your saved sign-in" })).toBeInTheDocument();
    expect(await screen.findByText(/keychain is locked or unavailable/)).toBeInTheDocument();
    expect(screen.queryByLabelText("Email")).not.toBeInTheDocument();
  });

  it("shows a sign-out failure beside Sign out", async () => {
    start(signedIn);
    vi.spyOn(api, "signOut").mockRejectedValue("Could not reach Switchify.");
    fireEvent.click(await screen.findByRole("button", { name: "Sign out" }));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Could not reach Switchify.");
    expect(alert.closest("section")).toContainElement(screen.getByRole("button", { name: "Sign out" }));
  });

  it("shows a delete failure inside the confirmation", async () => {
    start(signedIn);
    vi.spyOn(api, "deleteAccount").mockRejectedValue("Could not delete the account. Try again.");
    fireEvent.click(await screen.findByRole("button", { name: "Delete account…" }));
    fireEvent.click(screen.getByRole("button", { name: "Delete permanently" }));
    const confirm = screen.getByRole("group", { name: "Confirm account deletion" });
    expect(await within(confirm).findByRole("alert")).toHaveTextContent("Could not delete the account.");
  });

  it("lets a signed-in user turn off automatic pairing for this account", async () => {
    vi.spyOn(api, "account").mockResolvedValue(signedIn);
    vi.spyOn(api, "onAccount").mockResolvedValue(() => undefined);
    vi.spyOn(api, "settingsSync").mockResolvedValue({ status: "upToDate", lastSyncedAt: null, message: null });
    vi.spyOn(api, "onSettingsSync").mockResolvedValue(() => undefined);
    const onSettingsChange = vi.fn();
    render(<AccountSection settings={browserState.settings} onSettingsChange={onSettingsChange} />);
    const toggle = await screen.findByRole("checkbox", { name: "Approve phones on this account automatically" });
    expect(toggle).toBeChecked();
    expect(toggle).toHaveAccessibleDescription(/Turn this off if other people share the account/);
    expect(screen.getByRole("heading", { name: "Approve phones on this account automatically" })).toBeInTheDocument();
    fireEvent.click(toggle);
    expect(onSettingsChange).toHaveBeenCalledWith({ ...browserState.settings, autoApproveAccountDevices: false });
  });

  it("lets a computer with its own switch interface keep its switches out of sync", async () => {
    vi.spyOn(api, "account").mockResolvedValue(signedIn);
    vi.spyOn(api, "onAccount").mockResolvedValue(() => undefined);
    vi.spyOn(api, "settingsSync").mockResolvedValue({ status: "upToDate", lastSyncedAt: null, message: null });
    vi.spyOn(api, "onSettingsSync").mockResolvedValue(() => undefined);
    const onSettingsChange = vi.fn();
    const { rerender } = render(<AccountSection settings={browserState.settings} onSettingsChange={onSettingsChange} />);
    const toggle = await screen.findByRole("checkbox", { name: "Sync switches" });
    expect(toggle).toBeChecked();
    expect(toggle).toHaveAccessibleDescription(/different switch interface/);
    expect(syncedKinds()).toEqual(["Settings", "Switches", "Panels"]);
    fireEvent.click(toggle);
    expect(onSettingsChange).toHaveBeenCalledWith({ ...browserState.settings, syncSwitches: false });
    rerender(<AccountSection settings={{ ...browserState.settings, syncSwitches: false }} onSettingsChange={onSettingsChange} />);
    expect(screen.getByRole("checkbox", { name: "Sync switches" })).not.toBeChecked();
    expect(syncedKinds()).toEqual(["Settings", "Panels"]);
  });

  it("names what syncs, signed in or out", async () => {
    start(signedIn);
    await screen.findByRole("button", { name: "Sync now" });
    expect(syncedKinds()).toEqual(["Settings", "Switches", "Panels"]);
    cleanup();
    start(signedOut);
    await screen.findByLabelText("Email");
    expect(syncedKinds()).toEqual(["Settings", "Switches", "Panels"]);
  });

  it("hides automatic pairing while signed out", async () => {
    vi.spyOn(api, "account").mockResolvedValue(signedOut);
    vi.spyOn(api, "onAccount").mockResolvedValue(() => undefined);
    render(<AccountSection settings={browserState.settings} onSettingsChange={vi.fn()} />);
    await screen.findByLabelText("Email");
    expect(screen.queryByRole("checkbox", { name: "Approve phones on this account automatically" })).not.toBeInTheDocument();
    expect(screen.queryByRole("checkbox", { name: "Sync switches" })).not.toBeInTheDocument();
  });

  it("leaves switches out of what syncs when signed out with switch sync off", async () => {
    vi.spyOn(api, "account").mockResolvedValue(signedOut);
    vi.spyOn(api, "onAccount").mockResolvedValue(() => undefined);
    render(<AccountSection settings={{ ...browserState.settings, syncSwitches: false }} onSettingsChange={vi.fn()} />);
    await screen.findByLabelText("Email");
    expect(syncedKinds()).toEqual(["Settings", "Panels"]);
  });

});
