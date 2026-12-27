// Sending feedback: the public repository's page of issue forms, opened in the
// browser. The version and system are copied for the bug form, never anything
// from the library or the settings, and nothing is sent until the person
// submits it.

import { openLink } from "./open";
import { appInfo } from "./updates";

export const FEEDBACK_PAGE = "https://github.com/cvou7/murmur/issues/new/choose";

interface UserAgentData {
  getHighEntropyValues(hints: string[]): Promise<{ platform?: string; platformVersion?: string }>;
}

/**
 * "Windows 11", "Windows 10" or "Linux". The user-agent string says
 * "Windows NT 10.0" on both Windows versions, so the version comes from the
 * client hints: a platformVersion of 13 or more is Windows 11.
 */
export async function systemName(nav: Navigator = navigator): Promise<string> {
  const data = (nav as Navigator & { userAgentData?: UserAgentData }).userAgentData;
  if (data) {
    try {
      const { platform, platformVersion } = await data.getHighEntropyValues(["platformVersion"]);
      const major = Number.parseInt(platformVersion ?? "", 10);
      if (platform === "Windows" && major > 0) return major >= 13 ? "Windows 11" : "Windows 10";
    } catch {
      /* fall back to the user-agent string */
    }
  }
  if (nav.userAgent.includes("Windows")) return "Windows";
  if (nav.userAgent.includes("Linux")) return "Linux";
  return "Unknown system";
}

/** All that goes into a report, as one line. */
export const details = (version: string, system: string) => `Murmur ${version}, ${system}`;

/** Puts the line on the clipboard; false when the system wouldn't. */
export async function copyDetails(line: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(line);
    return true;
  } catch {
    return false;
  }
}

/** Copies the line, then opens the feedback page. True when it was copied. */
export async function openFeedback(line: string): Promise<boolean> {
  const copied = await copyDetails(line);
  await openLink(FEEDBACK_PAGE);
  return copied;
}

/**
 * The same for the command palette, which has no line to hand: the words to
 * show afterwards, or null without the desktop app.
 */
export async function sendFeedback(): Promise<string | null> {
  const info = await appInfo();
  if (!info) return null;
  const line = details(info.version, await systemName());
  return (await openFeedback(line)) ? `Copied “${line}” to paste into a bug report.` : null;
}
