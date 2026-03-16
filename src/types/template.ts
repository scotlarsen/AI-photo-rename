export interface TemplateToken {
  name: string;
  label: string;
  description: string;
  category: "date" | "camera" | "location" | "ai" | "file";
}

export const AVAILABLE_TOKENS: TemplateToken[] = [
  // Date tokens
  { name: "date", label: "{date}", description: "Date taken (YYYY-MM-DD)", category: "date" },
  { name: "date:YYYY-MM-DD", label: "{date:YYYY-MM-DD}", description: "Date with custom format", category: "date" },
  { name: "time", label: "{time}", description: "Time taken (HH-MM-SS)", category: "date" },
  { name: "datetime", label: "{datetime}", description: "Full date and time", category: "date" },

  // Camera tokens
  { name: "camera", label: "{camera}", description: "Camera make and model", category: "camera" },
  { name: "lens", label: "{lens}", description: "Lens model", category: "camera" },
  { name: "iso", label: "{iso}", description: "ISO speed", category: "camera" },
  { name: "aperture", label: "{aperture}", description: "Aperture (f-stop)", category: "camera" },
  { name: "shutter", label: "{shutter}", description: "Shutter speed", category: "camera" },

  // Location tokens
  { name: "city", label: "{city}", description: "City name from GPS", category: "location" },
  { name: "country", label: "{country}", description: "Country name from GPS", category: "location" },
  { name: "location", label: "{location}", description: "City-Country combined", category: "location" },

  // AI tokens
  { name: "description", label: "{description}", description: "AI-generated description", category: "ai" },
  { name: "people", label: "{people}", description: "Detected people (face recognition)", category: "ai" },

  // File tokens
  { name: "original", label: "{original}", description: "Original filename (no ext)", category: "file" },
  { name: "seq", label: "{seq}", description: "Sequence number", category: "file" },
  { name: "seq:3", label: "{seq:3}", description: "Sequence (zero-padded to 3)", category: "file" },
  { name: "ext", label: "{ext}", description: "File extension", category: "file" },
];

export const DEFAULT_TEMPLATE = "{date}_{location}_{description}.{ext}";
