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

export async function pickFolder(title: string, defaultPath?: string): Promise<string | null> {
  return invoke("pick_folder", { title, defaultPath: defaultPath ?? null });
}

export interface SubdirInfo {
  name: string;
  path: string;
  photo_count: number;
  has_children: boolean;
}

export async function listSubdirectories(path: string): Promise<SubdirInfo[]> {
  return invoke("list_subdirectories", { path });
}

export interface QuickLocation {
  /** "drive" | "shell" | "onedrive" */
  kind: string;
  name: string;
  path: string;
}

export async function listQuickLocations(): Promise<QuickLocation[]> {
  return invoke("list_quick_locations");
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
export type FaceCategoryType = "male" | "female" | "pet";

export interface FaceEntry {
  id: string;
  person_id: string;
  name: string;
  image_path: string;
  data_url: string;
  created_at: string;
  category?: FaceCategoryType | null;
  sample_score?: FaceSampleScore | null;
  coverage_score?: PersonCoverageScore | null;
}

export interface DetectedFace {
  id: string;
  crop_path: string;
  data_url: string;
  bbox: [number, number, number, number];
  category: FaceCategoryType;
}

export interface RecognitionResult {
  file_path: string;
  people: string[];
}

export interface RecognitionCandidateSnapshot {
  name: string;
  score: number;
  best_sample: number;
  centroid_similarity: number;
}

export interface RecognitionDecision {
  face_index: number;
  source: string;
  detected_category?: string | null;
  accepted_name?: string | null;
  accepted_score?: number | null;
  acceptance_mode?: string | null;
  added_to_output: boolean;
  rejection_reason?: string | null;
  top_candidates: RecognitionCandidateSnapshot[];
}

export interface RecognitionDiagnosticsSummary {
  primary_gemini_detections: number;
  second_pass_gemini_detections: number;
  direct_insightface_detections: number;
  accepted_primary_gemini_matches: number;
  accepted_second_pass_gemini_matches: number;
  accepted_direct_matches: number;
  accepted_borderline_matches: number;
  rejected_faces: number;
}

export interface RecognitionDiagnosticsReport {
  generated_at: string;
  file_path: string;
  matched_people: string[];
  summary: RecognitionDiagnosticsSummary;
  decisions: RecognitionDecision[];
}

export interface FaceSampleQuality {
  face_id: string;
  image_path: string;
  category?: FaceCategoryType | null;
  has_embedding: boolean;
  centroid_similarity?: number | null;
  is_outlier: boolean;
}

export interface PersonQualityReport {
  person_id: string;
  name: string;
  face_count: number;
  embedded_face_count: number;
  missing_embedding_face_ids: string[];
  category?: FaceCategoryType | null;
  centroid_available: boolean;
  mean_pairwise_similarity?: number | null;
  min_pairwise_similarity?: number | null;
  max_pairwise_similarity?: number | null;
  coverage_score: PersonCoverageScore;
  flags: string[];
  samples: FaceSampleQuality[];
}

export interface PersonCoverageScore {
  rating: "strong" | "medium" | "weak";
  score: number;
  sample_count: number;
  reasons: string[];
  warnings: string[];
}

export interface FaceLibraryQualitySummary {
  total_faces: number;
  total_people: number;
  people_with_single_sample: number;
  people_with_missing_embeddings: number;
  people_with_outliers: number;
  faces_missing_embeddings: number;
  outlier_faces: number;
}

export interface FaceLibraryQualityReport {
  generated_at: string;
  summary: FaceLibraryQualitySummary;
  people: PersonQualityReport[];
}

export interface FaceSampleScore {
  rating: "good" | "usable" | "poor";
  score: number;
  summary: string;
  reasons: string[];
  warnings: string[];
  detected_face_count: number;
  has_embedding: boolean;
  target_person_name?: string | null;
  target_score?: number | null;
  nearest_other_name?: string | null;
  nearest_other_score?: number | null;
  margin_to_other?: number | null;
  is_outlier_for_target: boolean;
  is_ambiguous_with_other: boolean;
}

export async function listFaces(dataDir: string): Promise<FaceEntry[]> {
  return invoke("list_faces", { dataDir });
}

export async function addFace(dataDir: string, name: string, sourceImagePath: string, personId?: string, category?: string): Promise<FaceEntry> {
  return invoke("add_face", { dataDir, name, sourceImagePath, personId: personId ?? null, category: category ?? null });
}

export async function updateFaceCategory(dataDir: string, faceId: string, category: string): Promise<void> {
  return invoke("update_face_category", { dataDir, faceId, category });
}

export async function removeFace(dataDir: string, faceId: string): Promise<void> {
  return invoke("remove_face", { dataDir, faceId });
}

export async function renameFace(dataDir: string, faceId: string, newName: string, personId?: string): Promise<void> {
  return invoke("rename_face", { dataDir, faceId, newName, personId: personId ?? null });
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

export async function analyzeFaceLibraryQuality(dataDir: string): Promise<FaceLibraryQualityReport> {
  return invoke("analyze_face_library_quality", { dataDir });
}

export async function scoreFaceSample(
  dataDir: string,
  imagePath: string,
  personId?: string,
  category?: FaceCategoryType,
): Promise<FaceSampleScore> {
  return invoke("score_face_sample", {
    dataDir,
    imagePath,
    personId: personId ?? null,
    category: category ?? null,
  });
}

// ============================================================================
// Face Clustering commands (cluster-first workflow)
// See docs/facial_recognition.md
// ============================================================================

export interface FaceDetectionDTO {
  id: string;
  photo_hash: string;
  photo_path: string;
  bbox: [number, number, number, number];
  crop_path: string;
  embedding?: number[] | null;
  category: string;
  cluster_id?: string | null;
  detected_at: string;
  synced_at?: string | null;
  /// Base64 JPEG data URL. Populated on responses to the frontend; missing
  /// in backend-internal contexts.
  data_url?: string | null;
}

export interface FaceClusterDTO {
  id: string;
  label?: string | null;
  person_id?: string | null;
  category: string;
  centroid?: number[] | null;
  member_count: number;
  created_at: string;
  updated_at: string;
  synced_at?: string | null;
}

export interface ScanEndpoints {
  gemini_api_endpoint: string;
  insightface_endpoint: string;
  /** Min face bbox fraction (0.0-1.0). Faces smaller than this % of the
   *  image dimension are dropped before embedding. Default 0.08 (8%). */
  min_face_fraction?: number;
}

export interface ScanPhotoResult {
  photo_path: string;
  photo_hash: string;
  detections: FaceDetectionDTO[];
  from_cache: boolean;
}

export interface MatchAssignment {
  detection_id: string;
  cluster_id: string;
  similarity: number;
}

export interface NewClusterInfo {
  cluster_id: string;
  category: string;
  detection_ids: string[];
}

export interface ClusterWithDetections {
  cluster_id: string;
  label: string | null;
  category: string;
  detections: FaceDetectionDTO[];
}

export interface ClusterReview {
  matched: MatchAssignment[];
  new_clusters: NewClusterInfo[];
  orphans: string[];
  /** Full snapshot of every cluster with members from this scan — labeled
   *  AND unlabeled. The UI should render this instead of reconstructing
   *  from new_clusters alone, so previously-labeled clusters persist
   *  visibly across rescans. */
  clusters: ClusterWithDetections[];
}

export interface ClusterThresholds {
  match_existing: number;
  hac_people: number;
  hac_pets: number;
}

export async function computePhotoHash(filePath: string): Promise<string> {
  return invoke("compute_photo_hash", { filePath });
}

/**
 * Probe the InsightFace REST sidecar's /health endpoint. Throws with a
 * human-friendly message if the service is unreachable, so the UI can
 * fail fast instead of silently producing 0 clusters from N detections.
 */
export async function checkInsightfaceHealth(endpoint: string): Promise<void> {
  return invoke("check_insightface_health", { endpoint });
}

export async function scanPhotoForFaces(
  filePath: string,
  dataDir: string,
  endpoints: ScanEndpoints,
  force: boolean,
): Promise<ScanPhotoResult> {
  return invoke("scan_photo_for_faces", { filePath, dataDir, endpoints, force });
}

export async function scanPhotosForFacesBatch(
  filePaths: string[],
  dataDir: string,
  endpoints: ScanEndpoints,
  force: boolean,
  concurrency?: number,
): Promise<Array<{ Ok: ScanPhotoResult } | { Err: string }>> {
  return invoke("scan_photos_for_faces_batch", {
    filePaths,
    dataDir,
    endpoints,
    force,
    concurrency: concurrency ?? null,
  });
}

export async function clusterDetections(
  detectionIds: string[],
  dataDir: string,
  thresholds?: ClusterThresholds,
): Promise<ClusterReview> {
  return invoke("cluster_detections", {
    detectionIds,
    dataDir,
    thresholds: thresholds ?? null,
  });
}

export async function labelCluster(
  clusterId: string,
  name: string,
  dataDir: string,
  category?: string,
): Promise<void> {
  return invoke("label_cluster", {
    clusterId,
    name,
    category: category ?? null,
    dataDir,
  });
}

export async function updateClusterCategory(
  clusterId: string,
  category: "male" | "female" | "pet",
  dataDir: string,
): Promise<void> {
  return invoke("update_cluster_category", { clusterId, category, dataDir });
}

export async function moveFaceToCluster(
  detectionId: string,
  targetClusterId: string | null,
  dataDir: string,
): Promise<void> {
  return invoke("move_face_to_cluster", {
    detectionId,
    targetClusterId,
    dataDir,
  });
}

export async function splitCluster(
  detectionIds: string[],
  dataDir: string,
): Promise<string> {
  return invoke("split_cluster", { detectionIds, dataDir });
}

export async function mergeClusters(
  sourceId: string,
  destId: string,
  dataDir: string,
): Promise<void> {
  return invoke("merge_clusters", { sourceId, destId, dataDir });
}

export async function removeCluster(
  clusterId: string,
  dataDir: string,
): Promise<void> {
  return invoke("remove_cluster", { clusterId, dataDir });
}

export async function removeDetection(
  detectionId: string,
  dataDir: string,
): Promise<void> {
  return invoke("remove_detection", { detectionId, dataDir });
}

export async function getPeopleForPhoto(
  photoPath: string,
  dataDir: string,
  maxPeople?: number,
): Promise<string[]> {
  return invoke("get_people_for_photo", {
    photoPath,
    dataDir,
    maxPeople: maxPeople ?? null,
  });
}

// AI Caption commands
export async function generateCaption(filePath: string, apiEndpoint: string): Promise<string> {
  return invoke("generate_caption", { filePath, apiEndpoint });
}

export async function generateCaptionsBatch(filePaths: string[], apiEndpoint: string): Promise<Array<string | null>> {
  return invoke("generate_captions_batch", { filePaths, apiEndpoint });
}
