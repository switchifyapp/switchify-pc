const advisory = "RUSTSEC-2026-0724";

// Only the unshipped Unix dependencies may use this exception. See #2002.
export function zbusException(packages, shipped) {
  const locked = packages.filter((entry) => entry.name === "zbus");
  if (locked.length !== 1 || locked[0].version !== "5.19.0") {
    throw new Error("Review or remove the " + advisory + " exception because the locked zbus version changed.");
  }
  if (!shipped.trim() || /^zbus v/m.test(shipped)) {
    throw new Error("Cannot exclude zbus from the desktop builds. Refusing to ignore " + advisory);
  }
  return advisory;
}
