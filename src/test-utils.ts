
import { fireEvent, screen, within } from "@testing-library/react";
import { vi } from "vitest";
import { api } from "./api";

type Api = typeof api;
type Subscription = { [K in keyof Api]: K extends `on${string}` ? K : never }[keyof Api];
type Handler<K extends Subscription> = Parameters<Api[K]>[0];

// Stands in for an `api.on*` subscription: the app's handler is kept and the
// returned function calls it, doing nothing until the app has subscribed.
// The spy is attached so a test can inspect or restore it.
export function captureHandler<K extends Subscription>(name: K) {
  let handler: Handler<K> | undefined;
  const spy = vi.spyOn(api, name).mockImplementation((async (next: Handler<K>) => {
    handler = next;
    return () => undefined;
  }) as never);
  const emit = (...args: Parameters<Handler<K>>) => (handler as ((...values: Parameters<Handler<K>>) => void) | undefined)?.(...args);
  return Object.assign(emit, { spy });
}

/** Opens a SettingNote's detail, found by what the note is about. */
export function showNoteDetail(about: string, container: Pick<typeof screen, "getByRole"> = screen) {
  fireEvent.click(container.getByRole("button", { name: `More about ${about}` }));
}

/** Opens one Settings category by its menu label, the way a person would: Settings in the sidebar, then the category. */
export async function openSettingsCategory(label: string) {
  fireEvent.click(within(await screen.findByRole("navigation", { name: "Pages" })).getByRole("button", { name: "Settings" }));
  fireEvent.click(within(screen.getByRole("navigation", { name: "Settings categories" })).getByRole("button", { name: label }));
}
