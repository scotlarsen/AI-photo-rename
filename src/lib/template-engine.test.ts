import { describe, it, expect } from "vitest";
import { renderTemplate, sanitizeFilename, formatDate, formatTime } from "./template-engine";
import type { PhotoMetadata } from "../types/photo";

function makePhoto(overrides: Partial<PhotoMetadata> = {}): PhotoMetadata {
  return {
    file_path: "/photos/IMG_001.jpg",
    file_name: "IMG_001.jpg",
    file_extension: "jpg",
    file_size: 1024,
    date_taken: "2024-03-15",
    time_taken: "14:30:00",
    datetime_original: "2024:03:15 14:30:00",
    camera_make: "Canon",
    camera_model: "EOS R5",
    lens_model: "RF 24-70mm F2.8L",
    focal_length: "50",
    aperture: "f2.8",
    shutter_speed: "1/250",
    iso: 800,
    gps_latitude: 48.8566,
    gps_longitude: 2.3522,
    gps_altitude: null,
    city: "Paris",
    region: null,
    country: "France",
    ai_description: "sunset over eiffel tower",
    ai_rotation: null,
    detected_people: null,
    width: 6720,
    height: 4480,
    thumbnail_path: null,
    ...overrides,
  };
}

describe("sanitizeFilename", () => {
  it("replaces spaces with hyphens", () => {
    expect(sanitizeFilename("hello world")).toBe("hello-world");
  });

  it("replaces colons, slashes, and other illegal chars", () => {
    expect(sanitizeFilename("foo/bar:baz")).toBe("foo-bar-baz");
  });

  it("lowercases output", () => {
    expect(sanitizeFilename("Hello World")).toBe("hello-world");
  });

  it("trims leading/trailing hyphens", () => {
    expect(sanitizeFilename("  spaces  ")).toBe("spaces");
  });

  it("collapses multiple hyphens", () => {
    expect(sanitizeFilename("a::b")).toBe("a-b");
  });
});

describe("renderTemplate", () => {
  it("renders basic template with date, location, description", () => {
    const result = renderTemplate(
      "{date}_{location}_{description}.{ext}",
      makePhoto(),
      1
    );
    expect(result).toBe("2024-03-15_paris-france_sunset-over-eiffel-tower.jpg");
  });

  it("renders time token with hyphens instead of colons", () => {
    const result = renderTemplate("{time}.{ext}", makePhoto(), 1);
    expect(result).toBe("14-30-00.jpg");
    expect(result).not.toContain(":");
  });

  it("renders datetime without colons or spaces", () => {
    const result = renderTemplate("{datetime}.{ext}", makePhoto(), 1);
    expect(result).not.toContain(":");
    expect(result).not.toContain(" ");
  });

  it("renders camera token from make + model", () => {
    const result = renderTemplate("{camera}.{ext}", makePhoto(), 1);
    expect(result).toBe("canon-eos-r5.jpg");
  });

  it("renders sequence with padding", () => {
    expect(renderTemplate("{seq:3}.{ext}", makePhoto(), 1)).toBe("001.jpg");
    expect(renderTemplate("{seq:3}.{ext}", makePhoto(), 42)).toBe("042.jpg");
  });

  it("renders sequence without padding", () => {
    expect(renderTemplate("{seq}.{ext}", makePhoto(), 7)).toBe("7.jpg");
  });

  it("renders original filename without extension", () => {
    const result = renderTemplate("{original}.{ext}", makePhoto(), 1);
    expect(result).toBe("IMG_001.jpg");
  });

  it("renders city and country tokens", () => {
    expect(renderTemplate("{city}_{country}.{ext}", makePhoto(), 1)).toBe(
      "paris_france.jpg"
    );
  });

  it("uses fallbacks when metadata is missing", () => {
    const photo = makePhoto({
      date_taken: null,
      time_taken: null,
      city: null,
      country: null,
      ai_description: null,
    });
    const result = renderTemplate(
      "{date}_{time}_{location}_{description}.{ext}",
      photo,
      1
    );
    expect(result).toBe(
      "unknown-date_unknown-time_unnamed.jpg"
    );
  });

  it("preserves unknown tokens", () => {
    const result = renderTemplate("{bogus}_{date}.{ext}", makePhoto(), 1);
    expect(result).toContain("{bogus}");
  });

  it("produces no illegal filename characters", () => {
    const result = renderTemplate(
      "{date}_{time}_{camera}_{description}.{ext}",
      makePhoto(),
      1
    );
    const illegal = /[/\\:*?"<>|]/;
    expect(illegal.test(result)).toBe(false);
  });

  it("handles lens token", () => {
    const result = renderTemplate("{lens}.{ext}", makePhoto(), 1);
    expect(result).toBe("rf-24-70mm-f2.8l.jpg");
  });

  it("handles iso token", () => {
    const result = renderTemplate("{iso}.{ext}", makePhoto(), 1);
    expect(result).toBe("800.jpg");
  });

  it("handles missing camera gracefully", () => {
    const photo = makePhoto({ camera_make: null, camera_model: null });
    const result = renderTemplate("{camera}.{ext}", photo, 1);
    expect(result).toBe("unknown-camera.jpg");
  });

  it("renders {time:hhmmss} without separators", () => {
    const result = renderTemplate("{time:hhmmss}.{ext}", makePhoto(), 1);
    expect(result).toBe("143000.jpg");
  });

  it("renders {time:hh-mm} without seconds", () => {
    const result = renderTemplate("{time:hh-mm}.{ext}", makePhoto(), 1);
    expect(result).toBe("14-30.jpg");
  });

  it("renders {date:YYYYMMDD} without separators", () => {
    const result = renderTemplate("{date:YYYYMMDD}.{ext}", makePhoto(), 1);
    expect(result).toBe("20240315.jpg");
  });

  it("renders {date:YYYY-MM-DD} with hyphens", () => {
    const result = renderTemplate("{date:YYYY-MM-DD}.{ext}", makePhoto(), 1);
    expect(result).toBe("2024-03-15.jpg");
  });

  it("renders {date:YYYY} year only", () => {
    const result = renderTemplate("{date:YYYY}.{ext}", makePhoto(), 1);
    expect(result).toBe("2024.jpg");
  });

  it("strips colons from format specifiers like {time:HH:mm:ss}", () => {
    const result = renderTemplate("{time:HH:mm:ss}.{ext}", makePhoto(), 1);
    expect(result).not.toContain(":");
    expect(result).toBe("14-30-00.jpg");
  });

  it("updates preview when format changes", () => {
    const photo = makePhoto();
    const r1 = renderTemplate("{time:hhmmss}.{ext}", photo, 1);
    const r2 = renderTemplate("{time:hh-mm-ss}.{ext}", photo, 1);
    const r3 = renderTemplate("{time}.{ext}", photo, 1);
    expect(r1).toBe("143000.jpg");
    expect(r2).toBe("14-30-00.jpg");
    expect(r3).toBe("14-30-00.jpg");
  });
});

describe("{people} token", () => {
  it("renders detected people names", () => {
    const photo = makePhoto({ detected_people: ["Alice", "Bob"] });
    const result = renderTemplate("{people}.{ext}", photo, 1);
    expect(result).toBe("alice_bob.jpg");
  });

  it("limits to 3 people max", () => {
    const photo = makePhoto({
      detected_people: ["Alice", "Bob", "Charlie", "Diana"],
    });
    const result = renderTemplate("{people}.{ext}", photo, 1);
    expect(result).toBe("alice_bob_charlie.jpg");
  });

  it("returns empty string when no people detected", () => {
    const photo = makePhoto({ detected_people: null });
    const result = renderTemplate("{date}_{people}.{ext}", photo, 1);
    // Empty people token should collapse via separator cleanup
    expect(result).toBe("2024-03-15.jpg");
  });

  it("returns empty string for empty array", () => {
    const photo = makePhoto({ detected_people: [] });
    const result = renderTemplate("{date}_{people}.{ext}", photo, 1);
    expect(result).toBe("2024-03-15.jpg");
  });

  it("sanitizes people names", () => {
    const photo = makePhoto({ detected_people: ["Mary Jane"] });
    const result = renderTemplate("{people}.{ext}", photo, 1);
    expect(result).toBe("mary-jane.jpg");
  });
});

describe("person word stripping", () => {
  it("strips person words from description when {people} is in template", () => {
    const photo = makePhoto({
      ai_description: "happy young girl smiling indoors",
      detected_people: ["Sophie"],
    });
    const result = renderTemplate("{people}_{description}.{ext}", photo, 1);
    expect(result).toBe("sophie_happy-smiling-indoors.jpg");
  });

  it("strips 'woman' from description when {people} is in template", () => {
    const photo = makePhoto({
      ai_description: "woman smiling cooking kitchen",
      detected_people: ["Yumi"],
    });
    const result = renderTemplate("{people}_{description}.{ext}", photo, 1);
    expect(result).toBe("yumi_smiling-cooking-kitchen.jpg");
  });

  it("keeps person words when {people} is NOT in template", () => {
    const photo = makePhoto({
      ai_description: "woman smiling cooking kitchen",
      detected_people: ["Yumi"],
    });
    const result = renderTemplate("{date}_{description}.{ext}", photo, 1);
    expect(result).toBe("2024-03-15_woman-smiling-cooking-kitchen.jpg");
  });

  it("keeps person words when no people detected", () => {
    const photo = makePhoto({
      ai_description: "happy young girl smiling indoors",
      detected_people: null,
    });
    // No {people} in template — person words kept
    const result = renderTemplate("{date}_{description}.{ext}", photo, 1);
    expect(result).toBe("2024-03-15_happy-young-girl-smiling-indoors.jpg");
  });
});

describe("formatDate", () => {
  it("substitutes YYYY, MM, DD", () => {
    expect(formatDate("2024-03-15", "YYYYMMDD")).toBe("20240315");
  });

  it("handles EXIF colon format", () => {
    expect(formatDate("2024:03:15", "YYYY-MM-DD")).toBe("2024-03-15");
  });

  it("handles partial format", () => {
    expect(formatDate("2024-03-15", "MM-DD")).toBe("03-15");
  });
});

describe("formatTime", () => {
  it("substitutes hh, mm, ss", () => {
    expect(formatTime("14:30:00", "hhmmss")).toBe("143000");
  });

  it("handles custom separators", () => {
    expect(formatTime("14:30:00", "hh-mm-ss")).toBe("14-30-00");
  });

  it("handles format without seconds", () => {
    expect(formatTime("14:30:00", "hhmm")).toBe("1430");
  });
});
