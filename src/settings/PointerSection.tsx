import { Button, Input, MoreOptions } from "../ui/controls";
import { useEffect, useState, type ReactNode } from "react";
import type { AppSettings } from "../types";
import { OptionGroup, SettingGroup, TimeStepper, Toggle, sizeOptions, type SettingsUpdate } from "./controls";
import { speedLevel, speedLevelLabel, speedPercent } from "./pointerSpeedScale";
import { autoScanRateLabel } from "../scanning/preferences";
import { formatSeconds, mouseBlockIntervalRange, mouseRepeatAccelerationRange, mouseRepeatIntervalRange, pointerScalePercentRange as speedRange } from "./timing";

// 0 keeps the mouse panel's scan speed; a set time is in mouseBlockIntervalRange.
const BLOCK_INTERVAL_DEFAULT_MS = 1000;
type BlockSpeedChoice = "scan" | "time";
/** Block speed and its choice that follows the mouse panel, named the same here and in the scan rate's note. */
export const blockSpeedLabel = "Block speed";
export const scanSpeedLabel = "Scan speed";
const blockSpeedOptions: { value: BlockSpeedChoice; label: string }[] = [
  { value: "scan", label: scanSpeedLabel },
  { value: "time", label: "Set a time" },
];

export function PointerSection({ settings, update, children, title = "Movement", description = "", section, manualScanRateMs }: { settings: AppSettings; update: SettingsUpdate; children?: ReactNode; title?: string; description?: string; section?: string; /** The mouse panel's auto scan rate while it scans manually. Blocks at Scan speed still hop at it. */ manualScanRateMs?: number }) {
  const percent = settings.pointerScalePercent;
  const blockInterval = settings.mouseBlockIntervalMs;
  const level = speedLevelLabel(percent);
  // A panel scanned by hand does not move between tiles, so Scan speed is the rate saved for automatic scanning.
  const savedScanRate = settings.mouseRepeatEnabled && !blockInterval ? manualScanRateMs : undefined;
  const [sliderLevel, setSliderLevel] = useState(level);
  useEffect(() => { setSliderLevel(level); }, [level, percent]);
  const changeSpeed = (next: number) => {
    if (next !== percent) update("pointerScalePercent", next);
  };
  return <SettingGroup title={title} description={description} section={section}>
      <fieldset className="pointer-speed" data-setting="pointer-speed"><legend>Pointer speed <strong>Level {level} of 10</strong></legend>
        <p>Fast covers more distance with each step.</p>
        <Input type="range" className="pointer-speed-slider" aria-label="Pointer speed" aria-valuetext={`Level ${speedLevel(percent).toFixed(3)} of 10`} min={1} max={10} step={0.1} value={sliderLevel} onChange={(event) => {
          setSliderLevel(event.target.value);
          changeSpeed(speedPercent(Number(event.target.value)));
        }} onKeyDown={(event) => {
          const delta = event.key === "ArrowRight" || event.key === "ArrowUp" ? speedRange.step : event.key === "ArrowLeft" || event.key === "ArrowDown" ? -speedRange.step : 0;
          if (!delta && event.key !== "Home" && event.key !== "End") return;
          event.preventDefault();
          const next = event.key === "Home" ? speedRange.min : event.key === "End" ? speedRange.max : Math.min(speedRange.max, Math.max(speedRange.min, percent + delta));
          setSliderLevel(speedLevelLabel(next));
          changeSpeed(next);
        }} />
        <div className="pointer-speed-ends" aria-hidden="true"><span>Slow</span><span>Fast</span></div>
        <MoreOptions label="Fine tune speed"><div className="pointer-speed-fine-tune">
          <p>Adjust the speed in small steps.</p>
          <p role="status" aria-live="polite">Fine-tuned level {speedLevel(percent).toFixed(3)} of 10</p>
          <div className="pointer-speed-steps">
            <Button className="secondary" disabled={percent <= speedRange.min} onClick={() => update("pointerScalePercent", percent - speedRange.step)}>Slower</Button>
            <Button className="secondary" disabled={percent >= speedRange.max} onClick={() => update("pointerScalePercent", percent + speedRange.step)}>Faster</Button>
          </div>
        </div></MoreOptions>
      </fieldset>
      <div className="block-movement" data-setting="move-in-blocks">
        <Toggle label="Move in blocks" checked={settings.mouseMovement === "blocks"} onChange={(value) => update("mouseMovement", value ? "blocks" : "smooth")}
          note={{ about: "moving in blocks", summary: "The mouse panel's arrows jump the pointer instead of gliding.", detail: "It moves a block at a time. You can also switch this with the Blocks tile on the panel's Speed and more page, or with a switch set to Move in blocks on / off." }} />
        <OptionGroup<AppSettings["mouseBlockSize"]> legend="Block size" columns="three" disabled={false} options={sizeOptions} value={settings.mouseBlockSize} onChange={(next) => update("mouseBlockSize", next)} />
        <OptionGroup<BlockSpeedChoice> legend={blockSpeedLabel} columns="three" disabled={!settings.mouseRepeatEnabled} options={blockSpeedOptions} value={blockInterval ? "time" : "scan"}
          onChange={(next) => update("mouseBlockIntervalMs", next === "scan" ? 0 : blockInterval || BLOCK_INTERVAL_DEFAULT_MS)}
          status={savedScanRate === undefined ? undefined : `${autoScanRateLabel}: ${formatSeconds(savedScanRate)}`}
          note={{
            about: "block speed",
            summary: savedScanRate !== undefined ? "Follows the auto scan rate while the mouse panel scans manually."
              : settings.mouseRepeatEnabled ? "How long the pointer waits between blocks when it keeps moving." : "Turn on Repeat mouse movement and scrolling to use this.",
            // What Scan speed means depends on how the panel scans, whichever choice is in use.
            detail: manualScanRateMs === undefined
              ? `${scanSpeedLabel} waits as long as the mouse panel takes to move between tiles, so you have as long to stop the pointer as to choose a tile. Set a time to make blocks move faster or slower than that, from 0.1 to 10 seconds.`
              : `In manual scanning the mouse panel does not move between tiles by itself, so ${scanSpeedLabel} waits the panel's auto scan rate between blocks. Choose Set a time to make blocks move faster or slower than that, from 0.1 to 10 seconds.`,
          }} />
        {blockInterval > 0 && <TimeStepper label="Time between blocks" range={mouseBlockIntervalRange} disabled={!settings.mouseRepeatEnabled} value={blockInterval} onChange={(next) => update("mouseBlockIntervalMs", next)} />}
      </div>
      <div className="repeat-settings" data-setting="repeat">
        <Toggle label="Repeat mouse movement and scrolling" checked={settings.mouseRepeatEnabled} onChange={(value) => update("mouseRepeatEnabled", value)} />
        {children}
        <MoreOptions label="Repeat timing"><div className="repeat-options">
          <TimeStepper label="Movement interval" range={mouseRepeatIntervalRange} disabled={!settings.mouseRepeatEnabled} value={settings.moveRepeatIntervalMs} onChange={(next) => update("moveRepeatIntervalMs", next)}
            note={{ about: "the movement interval", summary: "How often the pointer moves while it keeps going." }} />
          <TimeStepper label="Movement acceleration" range={mouseRepeatAccelerationRange} zeroLabel="Off" disabled={!settings.mouseRepeatEnabled} value={settings.mouseRepeatAccelerationDurationMs} onChange={(next) => update("mouseRepeatAccelerationDurationMs", next)}
            note={{ about: "movement acceleration", summary: "How long the pointer takes to build up to full speed.", detail: "Off moves at full speed straight away." }} />
          <TimeStepper label="Scroll interval" range={mouseRepeatIntervalRange} disabled={!settings.mouseRepeatEnabled} value={settings.scrollRepeatIntervalMs} onChange={(next) => update("scrollRepeatIntervalMs", next)}
            note={{ about: "the scroll interval", summary: "How often the page scrolls while scrolling keeps going." }} />
        </div></MoreOptions>
      </div>
  </SettingGroup>;
}
