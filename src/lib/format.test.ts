import { describe, expect, it } from "vitest";
import { classifyUrl, formatBytes, formatDuration, formatEta, formatSpeed } from "./format";

describe("formatBytes", () => {
  it("formats across units", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1536)).toBe("1.5 KB");
    expect(formatBytes(1024 * 1024 * 250)).toBe("250 MB");
    expect(formatBytes(null)).toBe("—");
  });
});

describe("formatSpeed", () => {
  it("handles zero and values", () => {
    expect(formatSpeed(0)).toBe("—");
    expect(formatSpeed(2 * 1024 * 1024)).toBe("2.0 MB/s");
  });
});

describe("formatDuration", () => {
  it("formats minutes and hours", () => {
    expect(formatDuration(65)).toBe("1:05");
    expect(formatDuration(3725)).toBe("1:02:05");
  });
});

describe("formatEta", () => {
  it("formats seconds, minutes, hours", () => {
    expect(formatEta(42)).toBe("42s");
    expect(formatEta(125)).toBe("2m 5s");
    expect(formatEta(7300)).toBe("2h 1m");
  });
});

describe("classifyUrl", () => {
  it("detects videos", () => {
    expect(classifyUrl("https://www.youtube.com/watch?v=dQw4w9WgXcQ").kind).toBe("video");
    expect(classifyUrl("youtu.be/dQw4w9WgXcQ").kind).toBe("video");
    expect(classifyUrl("https://youtube.com/shorts/abc123").kind).toBe("video");
  });
  it("detects playlists and channels", () => {
    expect(classifyUrl("https://www.youtube.com/playlist?list=PL123").kind).toBe("playlist");
    expect(classifyUrl("https://www.youtube.com/@somechannel/videos").kind).toBe("playlist");
  });
  it("detects video inside playlist", () => {
    expect(classifyUrl("https://www.youtube.com/watch?v=abc&list=PL123").kind).toBe("both");
  });
  it("rejects junk", () => {
    expect(classifyUrl("").kind).toBe("invalid");
    expect(classifyUrl("not a url").kind).toBe("invalid");
  });
  it("passes through other sites", () => {
    expect(classifyUrl("https://vimeo.com/123").kind).toBe("other");
  });
});
