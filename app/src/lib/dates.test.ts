import { describe, expect, it } from "vitest";
import { formatDate, formatDateTime, formatRelease } from "./dates";

describe("formatRelease", () => {
  it("shows as much as is known", () => {
    expect(formatRelease("2024")).toBe("2024");
    expect(formatRelease(2024)).toBe("2024");
    expect(formatRelease("2024-05")).toBe("2024, May");
    expect(formatRelease("2024-05-16")).toBe("2024, May 16");
    // No time zone shifts the day.
    expect(formatRelease("2024-01-01")).toBe("2024, Jan 1");
    expect(formatRelease("soon")).toBe("");
    expect(formatRelease(null)).toBe("");
  });
});

it("shows full dates year first, like release dates", () => {
  const d = new Date(2026, 4, 6, 15, 4);
  expect(formatDate(d)).toBe("2026, May 6");
  expect(formatDate(d.toISOString())).toBe("2026, May 6");
  expect(formatDateTime(d)).toMatch(/^2026, May 6, .*04/);
  expect(formatDate("not a date")).toBe("");
});
