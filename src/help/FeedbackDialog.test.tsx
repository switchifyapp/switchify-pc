import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { api } from "../api";
import type { TelemetryState } from "../types";
import { FeedbackDialog } from "./FeedbackDialog";

afterEach(() => { cleanup(); vi.restoreAllMocks(); });

const shared: TelemetryState = { consent: "enabled", available: true };

function show(telemetry: TelemetryState = shared, props: { shareDiagnostics?: () => void; onClose?: () => void } = {}) {
  const shareDiagnostics = props.shareDiagnostics ?? vi.fn();
  const onClose = props.onClose ?? vi.fn();
  render(<FeedbackDialog telemetry={telemetry} busy={false} shareDiagnostics={shareDiagnostics} onClose={onClose} returnFocus={null} />);
  return { shareDiagnostics, onClose };
}

const sendButton = () => screen.getByRole("button", { name: "Send feedback" });
const write = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } });

describe("feedback form", () => {
  it("sends the trimmed message, type and email, then thanks the user", async () => {
    const send = vi.spyOn(api, "sendFeedback").mockResolvedValue(undefined);
    const { onClose } = show();
    expect(screen.getByRole("dialog", { name: "Send feedback" })).toBeInTheDocument();
    expect(screen.getByLabelText("Type")).toHaveValue("suggestion");
    fireEvent.change(screen.getByLabelText("Type"), { target: { value: "bugReport" } });
    expect(screen.getByText("Something is not working as it should.")).toBeInTheDocument();
    write("Your feedback", "  Scanning stops after sleep  ");
    write("Email (optional)", " me@example.com ");
    await act(async () => { fireEvent.click(sendButton()); });
    expect(send).toHaveBeenCalledWith({ kind: "bugReport", message: "Scanning stops after sleep", contactEmail: "me@example.com" });
    expect(screen.getByRole("dialog", { name: "Thank you" })).toBeInTheDocument();
    const done = screen.getByRole("button", { name: "Done" });
    expect(done).toHaveFocus();
    fireEvent.click(done);
    expect(onClose).toHaveBeenCalled();
  });

  it("sends no email when the field is left empty", async () => {
    const send = vi.spyOn(api, "sendFeedback").mockResolvedValue(undefined);
    show();
    write("Your feedback", "Thanks");
    write("Email (optional)", "   ");
    await act(async () => { fireEvent.click(sendButton()); });
    expect(send).toHaveBeenCalledWith({ kind: "suggestion", message: "Thanks", contactEmail: null });
  });

  it("needs a message before it can be sent", () => {
    show();
    expect(sendButton()).toBeDisabled();
    write("Your feedback", "   ");
    expect(sendButton()).toBeDisabled();
    write("Your feedback", "Hello");
    expect(sendButton()).toBeEnabled();
  });

  it.each(["undecided", "disabled"] as const)("asks to share diagnostics when consent is %s", (consent) => {
    const { shareDiagnostics } = show({ consent, available: true });
    write("Your feedback", "Hello");
    expect(screen.getByText(/Feedback is sent with anonymous diagnostics, so they need to be on. This also sends anonymous error reports/)).toBeInTheDocument();
    expect(sendButton()).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Share diagnostics" }));
    expect(shareDiagnostics).toHaveBeenCalled();
  });

  it("moves focus on after Share diagnostics only when that button had it", () => {
    const view = (telemetry: TelemetryState) => <FeedbackDialog telemetry={telemetry} busy={false} shareDiagnostics={vi.fn()} onClose={vi.fn()} returnFocus={null} />;
    const off: TelemetryState = { consent: "undecided", available: true };
    const { rerender } = render(view(off));
    const message = screen.getByLabelText("Your feedback");
    message.focus();
    rerender(view(shared));
    expect(message).toHaveFocus();

    rerender(view(off));
    screen.getByRole("button", { name: "Share diagnostics" }).focus();
    rerender(view(shared));
    expect(message).toHaveFocus();

    write("Your feedback", "Hello");
    rerender(view(off));
    screen.getByRole("button", { name: "Share diagnostics" }).focus();
    rerender(view(shared));
    expect(sendButton()).toHaveFocus();
  });

  it("explains that a build without diagnostics cannot send feedback", () => {
    show({ consent: "undecided", available: false });
    write("Your feedback", "Hello");
    expect(screen.getByText("Feedback cannot be sent from this build.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Share diagnostics" })).not.toBeInTheDocument();
    expect(sendButton()).toBeDisabled();
  });

  it("keeps what was written and shows the error when sending fails", async () => {
    vi.spyOn(api, "sendFeedback").mockRejectedValue("Your feedback could not be sent. Check your internet connection and try again.");
    show();
    write("Your feedback", "Hello");
    await act(async () => { fireEvent.click(sendButton()); });
    expect(screen.getByRole("alert")).toHaveTextContent("Your feedback could not be sent.");
    expect(screen.getByLabelText("Your feedback")).toHaveValue("Hello");
    expect(sendButton()).toBeEnabled();
    expect(sendButton()).toHaveFocus();
  });

  it("cannot be closed while sending", async () => {
    let finish = () => {};
    vi.spyOn(api, "sendFeedback").mockReturnValue(new Promise<void>((resolve) => { finish = resolve; }));
    const { onClose } = show();
    write("Your feedback", "Hello");
    fireEvent.click(sendButton());
    expect(screen.getByRole("button", { name: "Sending…" })).toBeDisabled();
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    expect(onClose).not.toHaveBeenCalled();
    await act(async () => { finish(); });
    expect(screen.getByRole("dialog", { name: "Thank you" })).toBeInTheDocument();
  });

  it("keeps a written message when the page beside the dialog is pressed", () => {
    const { onClose } = show();
    const backdrop = () => document.querySelector<HTMLElement>("[data-dialog-backdrop]")!;
    write("Your feedback", "Hello");
    fireEvent.click(backdrop());
    expect(onClose).not.toHaveBeenCalled();
    write("Your feedback", "");
    fireEvent.click(backdrop());
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("closes with Escape or Cancel", () => {
    const { onClose } = show();
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onClose).toHaveBeenCalledTimes(2);
  });
});
