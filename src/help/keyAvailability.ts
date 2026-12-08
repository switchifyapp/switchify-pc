import type { DemoPlatform } from "./demonstrations";
import { canonicalKey, isLetterOrDigitKey, letterOrDigitFromCode } from "../panels/actions";

// Why a saved switch key cannot be used on this computer. Keys that a switch
// interface can send but this platform cannot capture: Windows reserves F12
// for debuggers, and macOS has no key codes above F20.
export function unavailableKeyReason(key: string, platform?: DemoPlatform) {
  const f = /^F(\d+)$/.exec(key);
  const number = f ? Number(f[1]) : null;
  if (platform === "windows" && key === "F12") return "Windows reserves F12, so it cannot be a switch key here. Set your interface to another key.";
  if (platform === "macos" && number !== null && number > 20) return `macOS has no ${key} key, so it cannot be a switch key here. Set your interface to F20 or lower.`;
  if (platform === "linux") return "Switch keys are not supported on this system yet.";
  return "This key is unavailable on this computer. Learn another key.";
}

// Told before learning, so a press that produces nothing is explained.
export function keysNotLearned(platform?: DemoPlatform) {
  if (platform === "windows") return "Windows reserves F12, so it will not be learned.";
  if (platform === "macos") return "F21 to F24 do not exist on macOS, so they will not be learned.";
  return null;
}

// Controller buttons 1 to 8, as switches save them.
const gamepadButton = /^Gamepad([1-8])$/;
// How a saved key reads on a badge: keyboard keys by name, controller
// buttons as "Gamepad 1" to "Gamepad 8".
export function switchKeyLabel(key: string) {
  const button = gamepadButton.exec(key);
  return button ? `Gamepad ${button[1]}` : key;
}
export function isGamepadButton(key: string) {
  return gamepadButton.test(key);
}
// Keys that type or edit text, besides letters and digits.
const editingKeys = new Set(["Space", "Enter", "Tab", "Backspace", "Delete", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Home", "End"]);
// Whether a switch on this key gets in the way of typing in a text field:
// it types or edits text. Function keys, Escape, Insert, Page Up and Down and
// gamepad buttons do not.
export function switchKeyTypes(key: string) {
  return isLetterOrDigitKey(key) || editingKeys.has(key);
}
// The saved switch key a keydown is. Windows saves letters and digits by the
// keyboard layout's virtual key, which the typed character gives (on AZERTY
// the key beside Tab is "A"); macOS saves them by position, which `code`
// gives. Space, Enter and the other named keys read the same everywhere.
export function switchKeyFromEvent(event: { key: string; code: string }, platform?: DemoPlatform) {
  const named = canonicalKey(event.key);
  if (event.code.startsWith("Numpad")) return keypadKey(event.code, named, platform);
  const byPosition = letterOrDigitFromCode(event.code);
  if (platform === "macos" && (byPosition || isLetterOrDigitKey(named ?? ""))) return byPosition ?? event.code;
  return named ?? (/^F\d+$/.test(event.key) ? event.key : null) ?? byPosition ?? event.code;
}
// Keypad keys are not the top-row keys switches save as digits. Windows
// reads keypad Enter as Enter, and with Num Lock off reads the other keypad
// keys as the keys they act as (Home, Up and so on), which the typed key
// gives. macOS keeps keypad keys apart, Enter included.
function keypadKey(code: string, named: string | null, platform?: DemoPlatform) {
  if (platform === "macos") return code;
  if (code === "NumpadEnter") return "Enter";
  return named !== null && !isLetterOrDigitKey(named) ? named : code;
}
// The keys nothing else types: F13 and up, within what this platform can capture.
export function highKeyRange(platform?: DemoPlatform) {
  return platform === "macos" ? "F13 to F20" : "F13 or higher";
}
// What to do when a switch is not recognised, as a settings note: set the
// interface mode first, then the detail on mouse modes and which keys to choose.
export function switchInterfaceAdvice(platform?: DemoPlatform) {
  return { about: "switch interfaces", summary: "Use your interface's keyboard or gamepad mode.", detail: `Mouse-click modes can't be learned. Assigned keys stay reserved while Switchify runs. If your interface can be programmed, choose ${highKeyRange(platform)} or a gamepad button.` };
}
