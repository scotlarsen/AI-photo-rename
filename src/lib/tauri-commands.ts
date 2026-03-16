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

export async function fixOrientation(filePaths: string[]): Promise<number> {
  return invoke("fix_orientation", { filePaths });
}

export async function rotateImage(filePath: string, degrees: number): Promise<void> {
  return invoke("rotate_image", { filePath, degrees });
}

export async function rotateImagesBatch(rotations: [string, number][]): Promise<number> {
  return invoke("rotate_images_batch", { rotations });
}

// AI Caption with rotation detection
export interface CaptionResult {
  caption: string;
  rotation: number;
}

export async function generateCaptionWithRotation(filePath: string, apiEndpoint: string): Promise<CaptionResult> {
  return invoke("generate_caption_with_rotation", { filePath, apiEndpoint });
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

export async function generateCopyPlan(photos: PhotoMetadata[], templatePattern: string, destination: string): Promise<RenamePlan> {
  return invoke("generate_copy_plan", { photos, templatePattern, destination });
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

// Face Recognition commands
export interface FaceEntry {
  id: string;
  name: string;
  image_path: string;
  data_url: string;
  created_at: string;
}

export interface DetectedFace {
  id: string;
  crop_path: string;
  data_url: string;
  bbox: [number, number, number, number];
}

export interface RecognitionResult {
  file_path: string;
  people: string[];
}

export async function listFaces(dataDir: string): Promise<FaceEntry[]> {
  return invoke("list_faces", { dataDir });
}

export async function addFace(dataDir: string, name: string, sourceImagePath: string): Promise<FaceEntry> {
  return invoke("add_face", { dataDir, name, sourceImagePath });
}

export async function removeFace(dataDir: string, faceId: string): Promise<void> {
  return invoke("remove_face", { dataDir, faceId });
}

export async function renameFace(dataDir: string, faceId: string, newName: string): Promise<void> {
  return invoke("rename_face", { dataDir, faceId, newName });
}

export async function detectFaces(filePath: string, apiEndpoint: string, outputDir: string): Promise<DetectedFace[]> {
  return invoke("detect_faces", { filePath, apiEndpoint, outputDir });
}

export async function detectFacesBatch(filePaths: string[], apiEndpoint: string, outputDir: string): Promise<DetectedFace[]> {
  return invoke("detect_faces_batch", { filePaths, apiEndpoint, outputDir });
}

export async function recognizeFaces(filePath: string, dataDir: string, apiEndpoint: string): Promise<string[]> {
  return invoke("recognize_faces", { filePath, dataDir, apiEndpoint });
}

export async function recognizeFacesBatch(filePaths: string[], dataDir: string, apiEndpoint: string): Promise<RecognitionResult[]> {
  return invoke("recognize_faces_batch", { filePaths, dataDir, apiEndpoint });
}

// AI Caption commands
export async function generateCaption(filePath: string, apiEndpoint: string): Promise<string> {
  return invoke("generate_caption", { filePath, apiEndpoint });
}

export async function generateCaptionsBatch(filePaths: string[], apiEndpoint: string): Promise<Array<string | null>> {
  return invoke("generate_captions_batch", { filePaths, apiEndpoint });
}
