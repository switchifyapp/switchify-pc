import { execFileSync } from "node:child_process";
import { zbusException } from "./zbus-exception.mjs";

const desktop = "src-tauri";
const targets = [
  "x86_64-pc-windows-msvc",
  "aarch64-pc-windows-msvc",
  "x86_64-apple-darwin",
  "aarch64-apple-darwin",
];

function desktopGraph(command, ...args) {
  return execFileSync("cargo", [
    command, "--locked", "--manifest-path", desktop + "/Cargo.toml", "--all-features", ...args,
  ], { encoding: "utf8", maxBuffer: 64 * 1024 * 1024, stdio: ["ignore", "pipe", "inherit"] });
}

function audit(directory, options = []) {
  execFileSync("cargo", ["audit", "--file", directory + "/Cargo.lock", ...options], { stdio: "inherit" });
}

// Unfiltered metadata includes dev dependencies, which cargo audit also checks.
const { packages } = JSON.parse(desktopGraph("metadata", "--format-version", "1"));
const shipped = desktopGraph("tree", "--edges", "normal,build", "--prefix", "none",
  ...targets.flatMap((target) => ["--target", target]));
const advisory = zbusException(packages, shipped);
console.log(`Ignoring ${advisory} for zbus outside the desktop builds (#2002).`);
audit(desktop, ["--ignore", advisory]);
for (const directory of ["src-tauri/startup-launcher", "src-tauri/cli", "src-tauri/panel-ipc", "tools/updater-signature-verifier"]) {
  audit(directory);
}
