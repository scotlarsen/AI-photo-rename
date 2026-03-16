import type { PhotoMetadata } from "../types/photo";

/**
 * Client-side template engine for instant preview rendering.
 * Mirrors the Rust template engine behavior.
 */
export function renderTemplate(
  pattern: string,
  photo: PhotoMetadata,
  sequence: number
): string {
  const result = pattern.replace(/\{(\w+)(?::([^}]+))?\}/g, (_match, token: string, format?: string) => {
    switch (token) {
      case "date":
        if (!photo.date_taken) return "unknown-date";
        return format ? formatDate(photo.date_taken, format) : photo.date_taken;

      case "time":
        if (!photo.time_taken) return "unknown-time";
        return format ? formatTime(photo.time_taken, format) : photo.time_taken.replace(/:/g, "-");

      case "datetime":
        return photo.datetime_original?.replace(/:/g, "-").replace(/ /g, "_") ?? "unknown-datetime";

      case "camera": {
        const make = photo.camera_make ?? "";
        const model = photo.camera_model ?? "";
        const combined = `${make}-${model}`.replace(/^-|-$/g, "");
        return combined ? sanitizeFilename(combined) : "unknown-camera";
      }

      case "lens":
        return photo.lens_model
          ? sanitizeFilename(photo.lens_model)
          : "unknown-lens";

      case "iso":
        return photo.iso?.toString() ?? "unknown-iso";

      case "aperture":
        return photo.aperture
          ? sanitizeFilename(photo.aperture)
          : "unknown-aperture";

      case "shutter":
        return photo.shutter_speed
          ? sanitizeFilename(photo.shutter_speed)
          : "unknown-shutter";

      case "city":
        return photo.city
          ? sanitizeFilename(photo.city)
          : "unknown-city";

      case "country":
        return photo.country
          ? sanitizeFilename(photo.country)
          : "unknown-country";

      case "location": {
        const city = photo.city;
        const country = photo.country;
        if (city && country) return sanitizeFilename(`${city}-${country}`);
        if (city) return sanitizeFilename(city);
        if (country) return sanitizeFilename(country);
        return "";
      }

      case "description": {
        if (!photo.ai_description) return "unnamed";
        // Only strip person words when {people} is in the template AND people were detected
        const hasPeopleToken = pattern.includes("{people}");
        const hasPeople = hasPeopleToken && photo.detected_people && photo.detected_people.length > 0;
        const desc = hasPeople
          ? stripPersonWords(photo.ai_description)
          : photo.ai_description;
        return sanitizeFilename(desc);
      }

      case "people": {
        if (!photo.detected_people || photo.detected_people.length === 0) return "";
        return photo.detected_people
          .slice(0, 3)
          .map((name) => sanitizeFilename(name))
          .join("_");
      }

      case "original": {
        const lastDot = photo.file_name.lastIndexOf(".");
        return lastDot > 0 ? photo.file_name.substring(0, lastDot) : photo.file_name;
      }

      case "seq": {
        if (format) {
          const width = parseInt(format, 10) || 1;
          return sequence.toString().padStart(width, "0");
        }
        return sequence.toString();
      }

      case "ext":
        return photo.file_extension;

      default:
        return `{${token}}`;
    }
  });

  // Final pass: strip any characters illegal in filenames (e.g. colons from format strings)
  return sanitizeRenderedFilename(result);
}

/**
 * Strip characters illegal in filenames from a fully rendered template string.
 * Unlike sanitizeFilename, this does NOT lowercase or trim — it only replaces unsafe chars.
 */
function sanitizeRenderedFilename(name: string): string {
  return name
    .replace(/[/\\:*?"<>|]/g, "-")
    .replace(/-{2,}/g, "-")
    .replace(/_{2,}/g, "_")        // collapse double underscores from empty tokens
    .replace(/[-_](?=\.)/g, "");   // remove trailing separator before extension
}

/**
 * Words describing people by gender/age/role that should be stripped from
 * AI descriptions when face recognition provides actual names.
 */
const PERSON_WORDS = new Set([
  "woman", "women", "man", "men", "girl", "girls", "boy", "boys",
  "child", "children", "person", "people", "baby", "infant", "toddler",
  "teen", "teenager", "lady", "gentleman", "female", "male",
  "young", "old", "elderly",
]);

/**
 * Remove generic person-descriptor words from a description when face
 * recognition provides actual names. Keeps scene/action words intact.
 */
function stripPersonWords(description: string): string {
  return description
    .split(/\s+/)
    .filter((word) => !PERSON_WORDS.has(word.toLowerCase()))
    .join(" ");
}

/**
 * Sanitize a string for use in filenames.
 * Replaces unsafe characters with hyphens, lowercases everything.
 */
export function sanitizeFilename(input: string): string {
  return input
    .replace(/[/\\:*?"<>|\s]/g, "-")
    .replace(/-{2,}/g, "-")
    .replace(/^-|-$/g, "")
    .toLowerCase();
}

/**
 * Format a date string (YYYY-MM-DD or YYYY:MM:DD) using a format pattern.
 * Supported placeholders: YYYY, MM, DD (case-insensitive).
 */
export function formatDate(dateStr: string, fmt: string): string {
  // Normalize EXIF date separators: "2024:03:15" → "2024-03-15"
  const normalized = dateStr.replace(/:/g, "-");
  const parts = normalized.split("-");
  if (parts.length < 3) return normalized;

  const [yyyy, mm, dd] = parts;
  return fmt
    .replace(/YYYY/gi, yyyy)
    .replace(/MM/g, mm)
    .replace(/DD/gi, dd);
}

/**
 * Format a time string (HH:MM:SS) using a format pattern.
 * Supported placeholders: hh/HH, mm, ss (case-insensitive for hh/ss).
 */
export function formatTime(timeStr: string, fmt: string): string {
  const parts = timeStr.split(":");
  if (parts.length < 2) return timeStr.replace(/:/g, "-");

  const hh = parts[0];
  const mm = parts[1];
  const ss = parts[2] ?? "00";

  return fmt
    .replace(/HH/gi, hh)
    .replace(/mm/g, mm)
    .replace(/ss/gi, ss);
}
