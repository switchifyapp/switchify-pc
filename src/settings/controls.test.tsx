import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ColourSwatches, SettingGroup, SettingNote, TimeStepper, Toggle } from "./controls";

describe("settings controls", () => {
  it("links a toggle's note summary to the switch as its description", () => {
    render(<Toggle label="Word prediction" checked={false} onChange={() => {}} note={{ summary: "Suggests up to five words as you type." }} />);
    const toggle = screen.getByRole("checkbox", { name: "Word prediction" });
    expect(toggle).toHaveAccessibleDescription("Suggests up to five words as you type.");
    expect(screen.getByText("Suggests up to five words as you type.")).toHaveClass("setting-note");
    expect(screen.queryByRole("button", { name: /^More about/ })).not.toBeInTheDocument();
  });

  it("keeps a toggle's note detail behind a named disclosure", () => {
    render(<Toggle label="Word prediction" checked={false} onChange={() => {}} note={{ about: "word prediction", summary: "Suggests words as you type.", detail: "Your typing never leaves this computer." }} />);
    expect(screen.getByRole("checkbox", { name: "Word prediction" })).toHaveAccessibleDescription("Suggests words as you type.");
    expect(screen.queryByText("Your typing never leaves this computer.")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "More about word prediction", expanded: false }));
    expect(screen.getByText("Your typing never leaves this computer.")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Show less about word prediction", expanded: true }));
    expect(screen.queryByText("Your typing never leaves this computer.")).not.toBeInTheDocument();
  });

  it("closes a note's detail when the same place shows a different note", () => {
    const note = (about: string) => <SettingNote about={about} summary={`Summary for ${about}.`} detail={`Detail for ${about}.`} />;
    const { rerender } = render(note("the Home menu"));
    fireEvent.click(screen.getByRole("button", { name: "More about the Home menu" }));
    expect(screen.getByText("Detail for the Home menu.")).toBeInTheDocument();
    rerender(note("the last mode"));
    expect(screen.getByRole("button", { name: "More about the last mode", expanded: false })).toBeInTheDocument();
    expect(screen.queryByText("Detail for the last mode.")).not.toBeInTheDocument();
    // The first note coming back starts closed too.
    rerender(note("the Home menu"));
    expect(screen.getByRole("button", { name: "More about the Home menu", expanded: false })).toBeInTheDocument();
    expect(screen.queryByText("Detail for the Home menu.")).not.toBeInTheDocument();
  });

  it("shows a setting group's description only when it has one", () => {
    render(<><SettingGroup id="movement" title="Movement"><span>Controls</span></SettingGroup><SettingGroup id="radar" title="Radar" description="Radar picks an area."><span>Speed</span></SettingGroup></>);
    expect(within(screen.getByRole("region", { name: "Movement" })).queryByRole("paragraph")).not.toBeInTheDocument();
    expect(within(screen.getByRole("region", { name: "Radar" })).getByRole("paragraph")).toHaveTextContent("Radar picks an area.");
  });

  it("leaves a toggle without a note undescribed", () => {
    render(<Toggle label="Start with system" checked onChange={() => {}} />);
    expect(screen.getByRole("checkbox", { name: "Start with system" })).not.toHaveAttribute("aria-describedby");
  });

  it("names a time stepper's group, buttons and value from its label", () => {
    const onChange = vi.fn();
    render(<TimeStepper label="Auto scan rate" range={{ min: 100, max: 10000, step: 100 }} value={1500} onChange={onChange} note={{ about: "the auto scan rate", summary: "Seconds per highlight." }} />);
    const group = screen.getByRole("group", { name: "Auto scan rate" });
    expect(group).toHaveAccessibleDescription("Seconds per highlight.");
    // The stepper states the range it takes, from its own range, in the note's detail.
    fireEvent.click(screen.getByRole("button", { name: "More about the auto scan rate" }));
    expect(screen.getByText("Set from 0.1 to 10 seconds.")).toBeInTheDocument();
    expect(screen.getByLabelText("Auto scan rate", { selector: "output" })).toHaveTextContent("1.5 s");
    fireEvent.click(screen.getByRole("button", { name: "Decrease auto scan rate by 0.1 seconds" }));
    expect(onChange).toHaveBeenLastCalledWith(1400);
    fireEvent.click(screen.getByRole("button", { name: "Increase auto scan rate by 0.1 seconds" }));
    expect(onChange).toHaveBeenLastCalledWith(1600);
  });

  it("names each colour swatch by its colour, in a named group", () => {
    const onChange = vi.fn();
    render(<>
      <ColourSwatches legend="Scanner colour" colours={["red", "blue"] as const} value="red" onChange={onChange} disabled={false} />
      <ColourSwatches legend="Overlay color" colours={["red", "white"] as const} value="white" onChange={() => {}} disabled />
    </>);
    const scanner = screen.getByRole("group", { name: "Scanner colour" });
    const overlay = screen.getByRole("group", { name: "Overlay color" });
    expect(screen.getAllByRole("radio", { name: "Red" })).toHaveLength(2);
    expect(scanner.querySelector('input[value="red"]')).toBeChecked();
    // Each group keeps its own choice.
    expect(overlay.querySelector('input[value="white"]')).toBeChecked();
    expect(overlay.querySelector('input[value="red"]')).toBeDisabled();
    expect(scanner.querySelector(".color-swatch")).toHaveAttribute("aria-hidden", "true");
    fireEvent.click(screen.getByRole("radio", { name: "Blue" }));
    expect(onChange).toHaveBeenCalledWith("blue");
  });
});
