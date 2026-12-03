import { menuPickerNames } from "../scanning/useSwitches";

/** True for a menu the pickers offer. */
export function isPickerMenu(menu: string): menu is keyof typeof menuPickerNames {
  return Object.hasOwn(menuPickerNames, menu);
}

/** The built-in menus a switch or a start panel can open, in picker order, less any in `except`. */
export function MenuOptions({ encode, except = [] }: { encode: (menu: string) => string; except?: readonly string[] }) {
  return <>{Object.entries(menuPickerNames).filter(([menu]) => !except.includes(menu)).map(([menu, name]) => <option key={menu} value={encode(menu)}>{name}</option>)}</>;
}

/** The user's panels as options, plus `missing`: a chosen panel since deleted, or not loaded yet. */
export function MyPanelOptions({ panels, encode, missing }: { panels: readonly { id: string; name: string }[]; encode: (id: string) => string; missing?: { value: string; label?: string } }) {
  if (panels.length === 0 && missing === undefined) return null;
  return (
    <optgroup label="My panels">
      {panels.map((panel) => <option key={panel.id} value={encode(panel.id)}>{panel.name}</option>)}
      {missing !== undefined && <option value={missing.value}>{missing.label ?? "Custom panel unavailable"}</option>}
    </optgroup>
  );
}
