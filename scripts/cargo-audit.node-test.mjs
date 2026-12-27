import assert from "node:assert/strict";
import test from "node:test";
import { checkException } from "./cargo-audit.mjs";

const desktop = "switchify-pc v1.42.1\nzbus_names v4.3.5\n";
const all = desktop + "zbus v5.19.0\nzbus v5.19.0 (*)\n";

test("the reviewed zbus version can remain outside the desktop builds", () => {
  assert.doesNotThrow(() => checkException(all, desktop));
});

test("a missing or changed zbus dependency requires review", () => {
  for (const tree of [desktop, "zbus v6.9.0", all + "zbus v5.18.0"]) {
    assert.throws(() => checkException(tree, desktop), /locked zbus version/);
  }
});

test("the exception requires a nonempty desktop tree without zbus", () => {
  for (const tree of ["", all, desktop + "zbus v6.9.0"]) {
    assert.throws(() => checkException(all, tree), /Cannot exclude zbus/);
  }
});
