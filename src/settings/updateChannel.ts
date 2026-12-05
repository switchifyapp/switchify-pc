import type { UpdateChannel, UpdateStatus } from "../types";

/** A build with a signed update feed; one without has nothing to check or choose. */
export function updatesConfigured(status: UpdateStatus) {
  return status !== "unconfigured";
}

export const updateChannelOptions = [
  { value: "stable", label: "Stable" },
  { value: "prerelease", label: "Pre-release" },
] as const satisfies ReadonlyArray<{ value: UpdateChannel; label: string }>;

/** The channel the user chose, or else the running build's own: a pre-release version has a hyphen before any build metadata. */
export function effectiveUpdateChannel(chosen: UpdateChannel | null, version: string): UpdateChannel {
  return chosen ?? (version.split("+")[0].includes("-") ? "prerelease" : "stable");
}

export function updateChannelLabel(channel: UpdateChannel) {
  return updateChannelOptions.find((option) => option.value === channel)?.label ?? channel;
}
