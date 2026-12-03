import { menuPickerNames } from "../scanning/useSwitches";

/** The built-in menus a switch or a start panel can open, in picker order. */
export function MenuOptions({ encode }: { encode: (menu: string) => string }) {
  return <>{Object.entries(menuPickerNames).map(([menu, name]) => <option key={menu} value={encode(menu)}>{name}</option>)}</>;
}

/** The user's panels as options, plus a chosen panel since deleted when `missing` is its value. */
export function MyPanelOptions({ panels, encode, missing }: { panels: readonly { id: string; name: string }[]; encode: (id: string) => string; missing?: string }) {
  if (panels.length === 0 && missing === undefined) return null;
  return (
    <optgroup label="My panels">
      {panels.map((panel) => <option key={panel.id} value={encode(panel.id)}>{panel.name}</option>)}
      {missing !== undefined && <option value={missing}>Custom panel unavailable</option>}
    </optgroup>
  );
}
