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
  return pattern.replace(/\{(\w+)(?::([^}]+))?\}/g, (_match, token: string, format?: string) => {
    switch (token) {
      case "date":
        return photo.date_taken ?? "unknown-date";

      case "time":
        return photo.time_taken?.replace(/:/g, "-") ?? "unknown-time";

      case "datetime":
        return photo.datetime_original?.replace(/[: ]/g, "-") ?? "unknown-datetime";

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
        return "unknown-location";
      }

      case "description":
        return photo.ai_description
          ? sanitizeFilename(photo.ai_description)
          : "unnamed";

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
