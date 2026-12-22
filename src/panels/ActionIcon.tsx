import * as glyphs from "./actionGlyphs";

const icons = new Map(Object.entries(glyphs));

/** The label already names the action for screen readers. */
export function ActionIcon({ name }: { name?: string }) {
  const Icon = name && icons.get(name);
  return Icon ? <Icon className="action-icon" aria-hidden="true" /> : null;
}
