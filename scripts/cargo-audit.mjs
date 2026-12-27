import { execFileSync } from "node:child_process";

const advisory = "RUSTSEC-2026-0724";
const reviewedVersion = "5.19.0";
const desktop = "src-tauri";
const targets = [
  "x86_64-pc-windows-msvc",
  "aarch64-pc-windows-msvc",
  "x86_64-apple-darwin",
  "aarch64-apple-darwin",
];

function dependencyTree(platforms) {
  return execFileSync("cargo", [
    "tree", "--locked", "--manifest-path", desktop + "/Cargo.toml",
    "--all-features", "--edges", "normal,build", "--prefix", "none",
    ...platforms.flatMap((platform) => ["--target", platform]),
  ], { encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] });
}

// Only the unshipped Unix dependencies may use this exception. See #2002.
export function checkException(all, shipped) {
  const versions = new Set(Array.from(all.matchAll(/^zbus v(\S+)/gm), (match) => match[1]));
  if (versions.size !== 1 || !versions.has(reviewedVersion)) {
    throw new Error("Review or remove the " + advisory + " exception because the locked zbus version changed.");
  }
  if (!shipped.trim() || /^zbus v/m.test(shipped)) {
    throw new Error("Cannot exclude zbus from the desktop builds. Refusing to ignore " + advisory);
  }
}

function audit(directory, options = []) {
  execFileSync("cargo", ["audit", "--file", directory + "/Cargo.lock", ...options], { stdio: "inherit" });
}

if (import.meta.main) {
  checkException(dependencyTree(["all"]), dependencyTree(targets));
  console.log(`Ignoring ${advisory} for zbus ${reviewedVersion} outside the desktop builds (#2002).`);
  audit(desktop, ["--ignore", advisory]);
  for (const directory of ["src-tauri/startup-launcher", "src-tauri/cli", "src-tauri/panel-ipc", "tools/updater-signature-verifier"]) {
    audit(directory);
  }
}
