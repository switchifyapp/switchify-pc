import { expect, it } from "vitest";
import capability from "../src-tauri/capabilities/main.json";
import { externalUrls } from "./externalUrls";

it("lets the opener open every page the app links to, and nothing else", () => {
  const opener = capability.permissions.find((permission) => typeof permission === "object" && permission.identifier === "opener:allow-open-url");
  const allowed = typeof opener === "object" ? opener.allow.map(({ url }) => url) : [];
  expect([...allowed].sort()).toEqual(Object.values(externalUrls).sort());
});
