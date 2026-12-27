// The ranges settings accept, set with a − / + stepper. Each takes any
// multiple of its step between its minimum and maximum, in milliseconds.
// They are the backend's ranges from src-tauri/src/timing.rs, written to
// settingsContract.json by the backend's settings contract test.
import contract from "./settingsContract.json";

export type TimeRange = { min: number; max: number; step: number };
const ranges: Record<keyof typeof contract.ranges, TimeRange> = contract.ranges;

export const dwellClickDelayRange = ranges.dwellClickDelay;
export const keyRepeatInitialDelayRange = ranges.keyRepeatInitialDelay;
export const keyRepeatIntervalRange = ranges.keyRepeatInterval;
export const mouseRepeatIntervalRange = ranges.mouseRepeatInterval;
export const mouseRepeatAccelerationRange = ranges.mouseRepeatAcceleration;
// A set time between block hops; 0 keeps the mouse panel's scan speed.
export const mouseBlockIntervalRange = ranges.mouseBlockInterval;
export const switchAcceptRange = ranges.switchAccept;
export const switchIgnoreRepeatRange = ranges.switchIgnoreRepeat;
// The backend takes any millisecond in this range, as earlier builds did;
// the stepper moves on the step.
export const holdIntervalRange = ranges.holdInterval;
export const firstItemRange = ranges.firstItem;
// How long an open panel goes without a switch before it hides; 0 is off.
export const hidePanelAfterRange = ranges.hidePanelAfter;
// The auto scan rate. Like the hold interval, any millisecond in the range
// is accepted; the stepper moves on the step.
export const scanRateRange = ranges.scanRate;
export const autoSelectDelayRange = ranges.autoSelectDelay;
// Pointer speed, a percentage of the base step rather than a time.
export const pointerScalePercentRange = ranges.pointerScalePercent;

/** A time as a number of seconds, without floating-point noise: 350 ms is 0.35. */
export function inSeconds(ms: number) {
  return Number((ms / 1000).toFixed(3));
}

/** A time in seconds, without floating-point noise: 350 ms is "0.35 s". */
export function formatSeconds(ms: number) {
  return `${inSeconds(ms)} s`;
}

/** The times a stepper takes, in words: "Set from Off to 3 seconds." `zeroLabel` names a time of 0. */
export function describeRange(range: TimeRange, zeroLabel?: string) {
  return `Set from ${range.min === 0 && zeroLabel ? zeroLabel : inSeconds(range.min)} to ${inSeconds(range.max)} seconds.`;
}

/**
 * One step from `ms` in `direction`, kept on the step and inside the range.
 * With `keepOffStep`, a whole step is added to the time as it is, so a saved
 * time between steps, such as an auto scan rate of 250 ms, stays between them.
 */
export function stepTime(ms: number, direction: -1 | 1, range: TimeRange, keepOffStep = false) {
  const onStep = keepOffStep ? ms : direction > 0 ? Math.floor(ms / range.step) * range.step : Math.ceil(ms / range.step) * range.step;
  return Math.min(range.max, Math.max(range.min, onStep + direction * range.step));
}
