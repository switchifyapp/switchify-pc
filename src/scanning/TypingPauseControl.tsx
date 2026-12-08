import type { ReactNode } from "react";
import { Button } from "../ui/controls";
import { formatSeconds } from "../settings/timing";
import type { TypingPause } from "./usePauseSwitchesForTyping";

const keepSwitchesLabel = "Use my switches to type";
/** How to end a pause with nothing but a switch. */
const holdToResumeHint = (typing: TypingPause) => `hold a switch for ${formatSeconds(typing.resumeHoldMs)} and release it`;

/**
 * Where switches stand while someone types in a field, with the way to keep
 * them on or pause them again. The status line, and while pausing applies
 * the way out, stay mounted: the line so a screen reader announces each
 * change, and the button because moving to it takes focus from the field,
 * which ends the pause.
 *
 * Unless `beforeTyping` is set, it is left out until a field has had focus,
 * so a form nobody typed in is not cluttered, and while no switch uses a key
 * that types. Focus arrives before any pause lands, so the line is mounted
 * before it has anything to announce.
 *
 * Without `buttons` it only says where switches stand and how to bring them
 * back with a switch, for a field with no room for buttons.
 */
export function TypingPauseControl({ typing, pausedMessage = "Switches paused while you type.", pausingNote = "Switches pause while you type here.", unneededMessage, beforeTyping = false, buttons = true }: {
  typing: TypingPause;
  pausedMessage?: string;
  /** Says when switches pause, ahead of the way to keep them on. */
  pausingNote?: string;
  /** What to say when no switch uses a key that types, if anything. */
  unneededMessage?: string;
  /** Show the controls before any field has had focus, and when no switch types. */
  beforeTyping?: boolean;
  /** Offer the buttons to keep switches on or pause them again (the default). */
  buttons?: boolean;
}) {
  const { status } = typing;
  if (!beforeTyping && (!typing.engaged || status.kind === "unneeded")) return null;
  let message: string;
  let control: ReactNode = null;
  switch (status.kind) {
    case "unneeded":
      // With no switches yet there is nothing to explain.
      message = status.switchesSaved ? unneededMessage ?? "" : "";
      break;
    case "on":
      message = status.releaseToResume
        ? "Release the switch to use your switches."
        : status.paused
          ? pausedMessage
          : status.windowInactive ? "Switches pause once Switchify PC is the active window." : "";
      control = !buttons
        ? status.paused && !status.releaseToResume && <p className="setting-note">To use your switches, {holdToResumeHint(typing)}, or leave this box.</p>
        : <>
          <p className="setting-note">{pausingNote} To type with your switches instead, choose {keepSwitchesLabel}, or {holdToResumeHint(typing)}.</p>
          <Button type="button" className="secondary" onClick={typing.keepSwitches}>{keepSwitchesLabel}</Button>
        </>;
      break;
    case "off":
    case "refused":
      message = status.kind === "refused"
        ? `Your switches are still on. ${status.reason}`
        : status.why === "gamepad"
          ? "Your switches stay on here, because your gamepad switches would stop too. Keys your switches use will not type."
          : "Your switches are on, so their keys will not type here.";
      if (buttons) control = <Button type="button" className="secondary" onClick={() => { typing.pause(); typing.refocus(); }}>Pause switches to type</Button>;
      break;
    default: {
      const unhandled: never = status;
      return unhandled;
    }
  }
  return <div className="switch-typing">
    <p role="status">{message}</p>
    {control}
  </div>;
}
