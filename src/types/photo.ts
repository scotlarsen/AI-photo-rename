export interface PhotoMetadata {
  file_path: string;
  file_name: string;
  file_extension: string;
  file_size: number;

  // Date/Time
  date_taken: string | null;
  time_taken: string | null;
  datetime_original: string | null;

  // Camera info
  camera_make: string | null;
  camera_model: string | null;
  lens_model: string | null;
  focal_length: string | null;
  aperture: string | null;
  shutter_speed: string | null;
  iso: number | null;

  // GPS
  gps_latitude: number | null;
  gps_longitude: number | null;
  gps_altitude: number | null;

  // Resolved location
  city: string | null;
  region: string | null;
  country: string | null;

  // AI-generated
  ai_description: string | null;

  // Image dimensions
  width: number | null;
  height: number | null;

  // Thumbnail
  thumbnail_path: string | null;
}

export interface ScanResult {
  files: string[];
  total_count: number;
  skipped_count: number;
}

export interface GeoLocation {
  city: string;
  region: string | null;
  country: string;
  country_code: string;
  distance_km: number;
}
