import { Button, Input } from "../ui/controls";
import { Heading, type HeadingLevel } from "../ui/patterns";
import type { AppSettings } from "../types";
import { useId, useState, type ReactNode, type Ref } from "react";
import type { SettingId } from "../find/index";
import { describeRange, formatSeconds, inSeconds, stepTime, type TimeRange } from "./timing";

// With labelledBy, the row's own heading (and optional description) names
// the switch, which then sits alone at the end of the row. A labelled toggle
// can carry a `note`, shown after the row as a SettingNote and linked to the
// switch with aria-describedby, so a screen reader reads its summary with the
// switch.
type ToggleName = { label: string; note?: NoteProps; labelledBy?: never; describedBy?: never } | { label?: never; note?: never; labelledBy: string; describedBy?: string };
export function Toggle({ checked, disabled = false, label, note, labelledBy, describedBy, onChange }: { checked: boolean; disabled?: boolean; onChange: (next: boolean) => void } & ToggleName) {
  const noteId = useId();
  const row = <label className={labelledBy ? "toggle-row toggle-bare" : "toggle-row"} data-disabled={disabled}>
    {!labelledBy && <span>{label}</span>}
    <Input type="checkbox" checked={checked} disabled={disabled} aria-labelledby={labelledBy} aria-describedby={note ? noteId : describedBy} onChange={(event) => onChange(event.target.checked)} />
    <span className="toggle" aria-hidden="true" />
  </label>;
  return note ? <>{row}<SettingNote id={noteId} {...note} /></> : row;
}

// `section` names the group for the page strip and Find; `setting` marks it as
// the home of one indexed setting, so a jump can land on it. `level` is 3 inside
// a category that has its own heading.
export function SettingGroup({ title, description, children, id, sectionRef, focusable = false, section, setting, level = 2 }: { title: string; description?: string; children: ReactNode; id?: string; sectionRef?: Ref<HTMLElement>; focusable?: boolean; section?: string; setting?: SettingId; level?: HeadingLevel }) {
  const headingId = id ? `${id}-heading` : undefined;
  return <section className="setting-group" id={id} ref={sectionRef} tabIndex={focusable ? -1 : undefined} aria-labelledby={headingId} data-section={section} data-setting={setting}><header><Heading level={level} id={headingId}>{title}</Heading>{description && <p>{description}</p>}</header><div className="setting-controls">{children}</div></section>;
}

// `note` renders beside the fieldset rather than inside it, by construction: a
// disclosure inside a disabled fieldset would inherit `disabled` and become
// unreachable. The fieldset keeps its programmatic link to the note through
// aria-describedby, and the wrapper keeps the note visually attached to its
// own group instead of floating a grid gap away from it. `status` is live
// state about the setting, such as the mode last used, shown under the group
// and read with it.
export function OptionGroup<T extends string | number>({ legend, options, value, onChange, disabled, columns, note, status, setting }: {
  legend: string;
  options: ReadonlyArray<{ value: T; label: ReactNode; description?: string }>;
  value: T;
  onChange: (next: T) => void;
  disabled: boolean;
  columns?: "three" | "four" | "five";
  note?: NoteProps;
  status?: ReactNode;
  setting?: SettingId;
}) {
  const noteId = useId();
  const statusId = useId();
  const describedBy = [note && noteId, status && statusId].filter(Boolean).join(" ") || undefined;
  const group = <fieldset disabled={disabled} aria-describedby={describedBy} data-setting={setting}><legend>{legend}</legend><div className={columns ? `segmented compact ${columns}` : "segmented compact"}>
    {options.map((option) => <Button type="button" key={option.value} aria-describedby={option.description ? noteId + option.value : undefined} aria-pressed={value === option.value} onClick={() => onChange(option.value)}>{option.label}{option.description && <span id={noteId + option.value} aria-hidden="true" className="option-description">{option.description}</span>}</Button>)}
  </div></fieldset>;
  return note || status ? <div className="option-with-note">{group}{note && <SettingNote id={noteId} {...note} />}{status && <p id={statusId} className="setting-note">{status}</p>}</div> : group;
}

export const overlayVisibilityOptions = [
  { value: "onInput", label: "On input" },
  { value: "whileControlling", label: "While controlling" },
] as const;

/** Small, Medium and Large, for the cursor overlay, mouse blocks and panels. */
export const sizeOptions = (["small", "medium", "large"] as const)
  .map((value) => ({ value, label: value[0].toUpperCase() + value.slice(1) }));

/** Line speed's names, from slowest; the saved value is the index. */
export const lineSpeedNames = ["Very slow", "Slow", "Medium", "Fast", "Very fast"] as const;
export const lineSpeedOptions = lineSpeedNames.map((label, value) => ({ label, value }));

// A colour chosen from swatches. Each choice shows its name beside the
// swatch, so it never depends on seeing the colour, and the radio buttons
// share a name only within this group.
export function ColourSwatches<T extends string>({ legend, colours, value, onChange, disabled, setting }: {
  legend: string;
  colours: readonly T[];
  value: T;
  onChange: (next: T) => void;
  disabled: boolean;
  setting?: SettingId;
}) {
  const name = useId();
  return <fieldset disabled={disabled} data-setting={setting}><legend>{legend}</legend><div className="color-options">
    {colours.map((colour) => <label key={colour}>
      <Input type="radio" name={name} value={colour} checked={value === colour} onChange={() => onChange(colour)} />
      <span className={`color-swatch ${colour}`} aria-hidden="true" />
      <span>{colour[0].toUpperCase() + colour.slice(1)}</span>
    </label>)}
  </div></fieldset>;
}

export type SettingsUpdate = <K extends keyof AppSettings>(key: K, value: AppSettings[K]) => void;

export function DisclosureButton({ label, expanded, onToggle, controls }: { label: string; expanded: boolean; onToggle: () => void; controls?: string }) {
  return <Button type="button" className="disclosure" aria-expanded={expanded} aria-controls={controls} onClick={onToggle}>{label}</Button>;
}

// Reveals content that is unmounted while collapsed, so the button only claims
// aria-controls while the target exists.
export function Disclosure({ label, expanded, onToggle, controls, children }: { label: string; expanded: boolean; onToggle: () => void; controls?: string; children: ReactNode }) {
  return <>
    <DisclosureButton label={label} expanded={expanded} onToggle={onToggle} controls={expanded ? controls : undefined} />
    {expanded && children}
  </>;
}

// A one-line summary, optionally with further detail behind a disclosure. The
// summary is short, static text (`npm run lint` holds every summary in the app
// to `noteSummaryWordLimit` in scripts/check-code-standards.mjs), so a note
// stays one line by default; anything longer goes in `detail`, and live values
// go in a status line. The detail must only add to the summary, never restate
// it, so nothing is read twice when it is open. `about` names the setting in
// the button label: several notes can share a panel, and an unqualified "More
// about this" would leave a screen-reader or switch-access user with
// identically named controls in their list. `moreLabel` replaces "More about
// …" on the closed button where a question reads better, such as "Still not
// working?"; the open button still says what it hides.
export type NoteProps = { summary: string; about?: never; detail?: never; moreLabel?: never } | { summary: string; about: string; detail: ReactNode; moreLabel?: string };

// A time set a step at a time with − and +, for settings that take any value
// in a range. `zeroLabel` names a time of 0, such as "Off". `keepOffStep`
// moves a saved time between steps by a whole step without rounding it. The
// note always has detail, since the stepper adds the range it takes there.
export function TimeStepper({ label, value, range, onChange, disabled = false, zeroLabel, keepOffStep = false, note, setting }: {
  label: string;
  value: number;
  range: TimeRange;
  onChange: (next: number) => void;
  disabled?: boolean;
  zeroLabel?: string;
  keepOffStep?: boolean;
  note?: { summary: string; about: string; detail?: ReactNode };
  setting?: SettingId;
}) {
  const noteId = useId();
  const step = inSeconds(range.step);
  const rangeText = describeRange(range, zeroLabel);
  // A fieldset, like OptionGroup: the legend names the group, and disabling
  // it disables both buttons.
  const stepper = <fieldset className="exact-speed time-stepper" disabled={disabled} data-setting={setting} aria-describedby={note ? noteId : undefined}>
    <legend>{label}</legend>
    <div className="scan-rate-stepper">
      <Button type="button" aria-label={`Decrease ${label.toLowerCase()} by ${step} seconds`} disabled={value <= range.min} onClick={() => onChange(stepTime(value, -1, range, keepOffStep))}>−</Button>
      <output aria-label={label} aria-live="polite">{value === 0 && zeroLabel ? zeroLabel : formatSeconds(value)}</output>
      <Button type="button" aria-label={`Increase ${label.toLowerCase()} by ${step} seconds`} disabled={value >= range.max} onClick={() => onChange(stepTime(value, 1, range, keepOffStep))}>+</Button>
    </div>
  </fieldset>;
  return note ? <div className="option-with-note">{stepper}<SettingNote id={noteId} about={note.about} summary={note.summary} detail={note.detail ? <>{note.detail} {rangeText}</> : rangeText} /></div> : stepper;
}

export function SettingNote({ id, summary, about, detail, moreLabel }: NoteProps & { id?: string }) {
  // When the same place shows a different note (another `about`), it starts
  // closed again, including when an earlier note comes back.
  const [expanded, setExpanded] = useState(false);
  const [shownAbout, setShownAbout] = useState(about);
  if (shownAbout !== about) {
    setShownAbout(about);
    setExpanded(false);
  }
  const generatedId = useId();
  const summaryId = id ?? generatedId;
  const detailId = `${summaryId}-detail`;
  return <div className="setting-note-block">
    <p className="setting-note" id={summaryId}>{summary}</p>
    {about && detail && <Disclosure
      label={expanded ? `Show less about ${about}` : moreLabel ?? `More about ${about}`}
      expanded={expanded}
      onToggle={() => setExpanded(!expanded)}
      controls={detailId}
    >
      <p className="setting-note" id={detailId}>{detail}</p>
    </Disclosure>}
  </div>;
}
