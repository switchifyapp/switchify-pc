import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ColourSwatches, SettingGroup, TimeStepper, Toggle } from "./controls";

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

  it("shows a setting group's description only when it has one", () => {
    const { container } = render(<><SettingGroup title="Movement"><span>Controls</span></SettingGroup><SettingGroup title="Radar" description="Radar picks an area."><span>Speed</span></SettingGroup></>);
    const [movement, radar] = container.querySelectorAll("header");
    expect(movement.querySelector("p")).toBeNull();
    expect(radar.querySelector("p")).toHaveTextContent("Radar picks an area.");
  });

  it("leaves a toggle without a note undescribed", () => {
    render(<Toggle label="Start with system" checked onChange={() => {}} />);
    expect(screen.getByRole("checkbox", { name: "Start with system" })).not.toHaveAttribute("aria-describedby");
  });

  it("names a time stepper's group, buttons and value from its label", () => {
    const onChange = vi.fn();
    render(<TimeStepper label="Auto scan rate" range={{ min: 100, max: 10000, step: 100 }} value={1500} onChange={onChange} note={{ summary: "Seconds per highlight." }} />);
    const group = screen.getByRole("group", { name: "Auto scan rate" });
    expect(group).toHaveAccessibleDescription("Seconds per highlight.");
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
