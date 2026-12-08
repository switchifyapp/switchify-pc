import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { api } from "../api";
import { externalUrls } from "../externalUrls";
import { IconButton, Input } from "./controls";
import { FeedbackMessage, FormField, Heading, SectionHeader, WebLink } from "./patterns";

it("associates a field with its help and validation message", () => {
  render(<FormField label="Name" hint="Use a short name." error="A name is required.">{(props) => <Input {...props} />}</FormField>);
  const input = screen.getByRole("textbox", { name: "Name" });
  expect(input).toHaveAttribute("aria-invalid", "true");
  expect(input).toHaveAccessibleDescription("Use a short name. A name is required.");
  expect(screen.getByRole("alert")).toHaveTextContent("A name is required.");
});

it("uses an alert for errors and a polite status for progress", () => {
  render(<><FeedbackMessage>Could not save.</FeedbackMessage><FeedbackMessage tone="status">Saved.</FeedbackMessage></>);
  expect(screen.getByRole("alert")).toHaveTextContent("Could not save.");
  expect(screen.getByRole("status")).toHaveTextContent("Saved.");
});

it("names an icon action independently of its decorative artwork", () => {
  render(<IconButton label="Remove row"><svg><title>Trash</title></svg></IconButton>);
  expect(screen.getByRole("button", { name: "Remove row" })).toHaveAttribute("title", "Remove row");
  expect(screen.getByRole("button").firstElementChild).toHaveAttribute("aria-hidden", "true");
});

it("heads a section at level 2 unless it sits inside another headed section", () => {
  render(<><SectionHeader title="Outer" /><SectionHeader title="Inner" description="Nested" level={3} /><Heading level={4}>Deepest</Heading></>);
  expect(screen.getByRole("heading", { name: "Outer", level: 2 })).toBeInTheDocument();
  expect(screen.getByRole("heading", { name: "Inner", level: 3 })).toBeInTheDocument();
  expect(screen.getByRole("heading", { name: "Deepest", level: 4 })).toBeInTheDocument();
});

it("opens a web link with the system's app, says when that fails, and lets it be tried again", async () => {
  const open = vi.spyOn(api, "openUrl").mockRejectedValueOnce(new Error("unavailable")).mockResolvedValueOnce();
  render(<p>Read <WebLink href={externalUrls.onlineGuide}>the guide</WebLink> first.</p>);
  const link = screen.getByRole("link", { name: "the guide" });
  expect(link).toHaveAttribute("href", externalUrls.onlineGuide);
  // The webview would otherwise try, and fail, to open the page itself.
  expect(fireEvent.click(link)).toBe(false);
  expect(open).toHaveBeenCalledWith(externalUrls.onlineGuide);
  expect(await screen.findByRole("alert")).toHaveTextContent("Could not open the link.");
  fireEvent.click(link);
  await waitFor(() => expect(screen.queryByRole("alert")).not.toBeInTheDocument());
  expect(open).toHaveBeenCalledTimes(2);
  open.mockRestore();
});
