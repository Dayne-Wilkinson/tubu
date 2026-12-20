import { describe, expect, it } from "vitest";
import {
  automaticCaptionLabel,
  defaultOptions,
  genericOptions,
  hasOverrides,
  heightLabel,
  languageName,
} from "./options";

describe("options helpers", () => {
  it("defaults to the everything profile", () => {
    const o = defaultOptions();
    expect(o.container).toBe("mkv");
    expect(o.audio.kind).toBe("all");
    expect(o.subtitles.kind).toBe("all");
    expect(o.embedThumbnail && o.embedChapters && o.embedMetadata).toBe(true);
    expect(hasOverrides(o)).toBe(false);
  });

  it("strips per-video overrides", () => {
    const o = { ...defaultOptions(), videoFormatId: "137", subtitleLangs: ["en"] };
    expect(hasOverrides(o)).toBe(true);
    const g = genericOptions(o);
    expect(hasOverrides(g)).toBe(false);
    expect(g.container).toBe("mkv");
  });

  it("labels heights and languages", () => {
    expect(heightLabel(2160)).toBe("4K (2160p)");
    expect(heightLabel(720)).toBe("720p");
    expect(languageName("und")).toBe("Unknown language");
    expect(languageName("en-orig")).toMatch(/English/);
    expect(languageName(null)).toBe("Unknown language");
  });

  it("labels translated captions as machine translations", () => {
    expect(automaticCaptionLabel({ auto: true, isOriginal: true })).toBe("auto");
    expect(automaticCaptionLabel({ auto: true, isOriginal: false })).toBe("machine translation");
    expect(automaticCaptionLabel({ auto: false, isOriginal: false })).toBeNull();
  });
});
