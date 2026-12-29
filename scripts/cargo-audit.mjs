import { execFileSync } from "node:child_process";

// No advisory is ignored. Document any exception in docs/dependency-audit.md first.
const lockfiles = [
  "src-tauri",
  "src-tauri/startup-launcher",
  "src-tauri/cli",
  "src-tauri/panel-ipc",
  "tools/updater-signature-verifier",
];

for (const directory of lockfiles) {
  execFileSync("cargo", ["audit", "--file", directory + "/Cargo.lock"], { stdio: "inherit" });
}
