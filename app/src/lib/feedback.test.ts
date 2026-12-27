import { describe, expect, it, vi } from "vitest";
import { details, FEEDBACK_PAGE, openFeedback, systemName } from "./feedback";

const nav = (userAgent: string, platformVersion?: string) =>
  ({
    userAgent,
    ...(platformVersion && { userAgentData: { getHighEntropyValues: async () => ({ platform: "Windows", platformVersion }) } }),
  }) as unknown as Navigator;

describe("feedback", () => {
  it("tells Windows 11 from Windows 10, which the user-agent string can't", async () => {
    const ua = "Mozilla/5.0 (Windows NT 10.0; Win64; x64)";
    expect(await systemName(nav(ua, "15.0.0"))).toBe("Windows 11");
    expect(await systemName(nav(ua, "10.0.0"))).toBe("Windows 10");
    expect(await systemName(nav(ua))).toBe("Windows");
    expect(await systemName(nav("Mozilla/5.0 (X11; Linux x86_64)"))).toBe("Linux");
  });

  it("copies only the version and system, and opens the public page of forms", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    const open = vi.fn();
    vi.stubGlobal("navigator", { clipboard: { writeText } });
    vi.stubGlobal("open", open);
    expect(await openFeedback(details("1.0.1", "Windows 11"))).toBe(true);
    expect(writeText).toHaveBeenCalledWith("Murmur 1.0.1, Windows 11");
    expect(open).toHaveBeenCalledWith(FEEDBACK_PAGE, "_blank", "noopener");
    vi.unstubAllGlobals();
  });
});
