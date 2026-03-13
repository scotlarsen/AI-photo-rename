import { invoke } from "@tauri-apps/api/core";
import type { PhotoMetadata, ScanResult, GeoLocation } from "../types/photo";
import type { RenamePlan } from "../types/rename";

// Filesystem commands
export async function scanFolder(path: string, recursive: boolean = true): Promise<ScanResult> {
  return invoke("scan_folder", { path, recursive });
}

export async function getSupportedExtensions(): Promise<string[]> {
  return invoke("get_supported_extensions");
}

// EXIF commands
export async function extractMetadata(filePath: string): Promise<PhotoMetadata> {
  return invoke("extract_metadata", { filePath });
}

export async function extractMetadataBatch(filePaths: string[]): Promise<Array<PhotoMetadata | null>> {
  return invoke("extract_metadata_batch", { filePaths });
}

// Thumbnail commands
export async function generateThumbnail(filePath: string, cacheDir: string): Promise<string> {
  return invoke("generate_thumbnail", { filePath, cacheDir });
}

export async function generateThumbnailsBatch(filePaths: string[], cacheDir: string): Promise<Array<string | null>> {
  return invoke("generate_thumbnails_batch", { filePaths, cacheDir });
}

// Geocoding commands
export async function reverseGeocode(latitude: number, longitude: number, dbPath: string): Promise<GeoLocation> {
  return invoke("reverse_geocode", { latitude, longitude, dbPath });
}

// Rename commands
export async function generateRenamePlan(photos: PhotoMetadata[], templatePattern: string): Promise<RenamePlan> {
  return invoke("generate_rename_plan", { photos, templatePattern });
}

export async function executeRenamePlan(plan: RenamePlan): Promise<RenamePlan> {
  return invoke("execute_rename_plan", { plan });
}

export async function undoLastRename(): Promise<RenamePlan> {
  return invoke("undo_last_rename");
}

export async function canUndo(): Promise<boolean> {
  return invoke("can_undo");
}

// AI Caption commands
export async function generateCaption(filePath: string, apiEndpoint: string): Promise<string> {
  return invoke("generate_caption", { filePath, apiEndpoint });
}

export async function generateCaptionsBatch(filePaths: string[], apiEndpoint: string): Promise<Array<string | null>> {
  return invoke("generate_captions_batch", { filePaths, apiEndpoint });
}
