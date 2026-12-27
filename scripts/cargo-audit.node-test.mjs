import assert from "node:assert/strict";
import test from "node:test";
import { zbusException } from "./zbus-exception.mjs";

const desktop = "switchify-pc v1.42.1\nzbus_names v4.3.5\n";
const reviewed = { name: "zbus", version: "5.19.0" };

test("the reviewed zbus version can remain outside the desktop builds", () => {
  assert.equal(zbusException([reviewed], desktop), "RUSTSEC-2026-0724");
});

test("a missing or changed zbus dependency requires review", () => {
  for (const packages of [[], [{ name: "zbus", version: "6.9.0" }]]) {
    assert.throws(() => zbusException(packages, desktop), /locked zbus version/);
  }
});

test("a second version in metadata blocks the exception even outside the shipped tree", () => {
  const packages = [reviewed, { name: "zbus", version: "5.18.0" }];
  assert.throws(() => zbusException(packages, desktop), /locked zbus version/);
});

test("the exception requires a nonempty desktop tree without zbus", () => {
  for (const tree of ["", desktop + "zbus v5.19.0 (*)", desktop + "zbus v6.9.0"]) {
    assert.throws(() => zbusException([reviewed], tree), /Cannot exclude zbus/);
  }
});
