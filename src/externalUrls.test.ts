import { expect, it } from "vitest";
import capability from "../src-tauri/capabilities/main.json";
import { externalUrls } from "./externalUrls";

// The opener matches each address as a glob, so a literal ? is written [?].
const asGlob = (url: string) => url.replaceAll("?", "[?]");

it("lets the opener open every page the app links to, and nothing else", () => {
  const opener = capability.permissions.find((permission) => typeof permission === "object" && permission.identifier === "opener:allow-open-url");
  const allowed = typeof opener === "object" ? opener.allow.map(({ url }) => url) : [];
  expect([...allowed].sort()).toEqual(Object.values(externalUrls).map(asGlob).sort());
});
