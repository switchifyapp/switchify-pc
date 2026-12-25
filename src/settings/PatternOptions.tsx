import { useEffect, useState } from "react";
import { useReducedMotion } from "../help/Demonstration";
import { itemScanningLabels, type ItemScanning } from "../scanning/preferences";
import { Button } from "../ui/controls";
import { OptionGroup } from "./controls";

// Each example reaches L. A seven-item row splits into groups of 3, 2 and 2.
const rows = ["ABCDEFG", "HIJKLMN"];
const letters = rows.join("");
const examples = [
  { value: "linear", description: "Scan one item at a time.", steps: [..."ABCDEFGHIJKL"], still: "L" },
  { value: "grouped", description: "Select a row, then an item.", steps: [...rows, ..."HIJKL"], still: rows[1] },
  { value: "rowGroups", description: "Select a row, then a group, then an item. Only rows of seven or more split into groups.", steps: [...rows, "HIJ", "KL", "K", "L"], still: "KL" },
] as const satisfies readonly { value: ItemScanning; description: string; steps: readonly string[]; still: string }[];
const stepCount = Math.max(...examples.map(example => example.steps.length));

export function PatternOptions({ value, disabled, onChange }: {
  value: ItemScanning;
  disabled: boolean;
  onChange: (choice: ItemScanning) => void;
}) {
  const reduced = useReducedMotion();
  const [step, setStep] = useState<number | null>(null);
  const nextStep = step === null ? 0 : step + 1 < stepCount ? step + 1 : null;
  const playing = step !== null && !reduced;
  useEffect(() => {
    if (!playing) return;
    const timer = window.setTimeout(() => setStep(nextStep), 750);
    return () => window.clearTimeout(timer);
  }, [playing, nextStep]);

  const options = examples.map(({ value, description, steps, still }) => {
    const highlight = step === null ? still : steps[Math.min(step, steps.length - 1)];
    return { value, description, label: <>
      <span>{itemScanningLabels[value]}</span>
      <span className="pattern-grid" aria-hidden="true">
        {[...letters].map(letter => <span key={letter} data-lit={highlight.includes(letter)}>{letter}</span>)}
      </span>
    </> };
  });
  return <div className="pattern-options">
    <OptionGroup legend="Choose how to scan items" options={options} disabled={disabled} value={value} onChange={onChange} />
    <Button className="text-button" onClick={() => setStep(playing ? null : nextStep)}>
      {reduced ? "Next example step" : playing ? "Stop examples" : "Show examples"}
    </Button>
    <p className="setting-note">See how each pattern reaches L without changing your settings.</p>
  </div>;
}
