import { useEffect } from "react";

/**
 * How focus last arrived in this window: from a key press or a pointer.
 *
 * A switch on a key that types never reaches this window while switches
 * listen, so a key press that did came from a keyboard. A click, including
 * one made by scanning, is a pointer press. Switching to another app forgets
 * a key press, since it says nothing about how focus arrives afterwards.
 */
let lastInput: "keyboard" | "pointer" = "pointer";
let watchers = 0;
const keyboard = () => { lastInput = "keyboard"; };
const pointer = () => { lastInput = "pointer"; };

/** Whether the latest input before now was a key press in this window. */
export function focusCameFromKeyboard() {
  return lastInput === "keyboard";
}

/** Keeps `focusCameFromKeyboard` up to date while any caller is mounted. */
export function useFocusSource() {
  useEffect(() => {
    if (watchers++ === 0) {
      window.addEventListener("keydown", keyboard, true);
      window.addEventListener("pointerdown", pointer, true);
      window.addEventListener("blur", pointer);
    }
    return () => {
      if (--watchers > 0) return;
      lastInput = "pointer";
      window.removeEventListener("keydown", keyboard, true);
      window.removeEventListener("pointerdown", pointer, true);
      window.removeEventListener("blur", pointer);
    };
  }, []);
}
