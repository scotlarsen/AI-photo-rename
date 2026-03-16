import { useCallback, useRef } from "react";
import { usePhotoStore } from "../stores/photoStore";
import { useSettingsStore } from "../stores/settingsStore";
import { useFaceStore } from "../stores/faceStore";
import {
  scanFolder,
  extractMetadata,
  generateThumbnail,
  reverseGeocode,
  generateCaptionWithRotation,
  recognizeFaces,
  listFaces,
} from "../lib/tauri-commands";
import { appDataDir } from "@tauri-apps/api/path";

export function usePhotos() {
  const {
    setPhotos,
    updatePhoto,
    setLoading,
    setLoadingProgress,
    setEnrichmentStatus,
    setAiReady,
    setAiGenerating,
    addAiCost,
  } = usePhotoStore();
  const { recursiveScan, aiEnabled, geminiEndpoint } = useSettingsStore();
  const abortRef = useRef<AbortController | null>(null);

  const loadPhotosFromFolder = useCallback(
    async (folderPath: string) => {
      setLoading(true);
      setLoadingProgress({ current: 0, total: 0 });
      setAiReady(false);

      try {
        // Step 1: Scan folder for image files
        const result = await scanFolder(folderPath, recursiveScan);
        setLoadingProgress({ current: 0, total: result.total_count });

        // Step 2: Extract metadata for each file
        const photos = [];
        for (let i = 0; i < result.files.length; i++) {
          try {
            const metadata = await extractMetadata(result.files[i]);
            photos.push(metadata);
          } catch (err) {
            console.error(`Failed to extract metadata: ${result.files[i]}`, err);
          }
          setLoadingProgress({ current: i + 1, total: result.total_count });
        }

        // Show photo grid immediately after metadata extraction
        setPhotos(photos);
        setLoading(false);
        setLoadingProgress(null);

        // --- Background enrichment (thumbnails, geocoding) ---

        // Step 3: Generate thumbnails (concurrent batches for speed)
        setEnrichmentStatus("Generating thumbnails...");
        const cacheDir = (await appDataDir()) + "/thumbnails";
        const THUMB_CONCURRENCY = 8;
        for (let i = 0; i < photos.length; i += THUMB_CONCURRENCY) {
          const batch = photos.slice(i, i + THUMB_CONCURRENCY);
          const results = await Promise.allSettled(
            batch.map((photo) => generateThumbnail(photo.file_path, cacheDir))
          );
          for (let j = 0; j < batch.length; j++) {
            const result = results[j];
            if (result.status === "fulfilled") {
              updatePhoto(batch[j].file_path, { thumbnail_path: result.value });
            }
          }
          setEnrichmentStatus(
            `Generating thumbnails... (${Math.min(i + THUMB_CONCURRENCY, photos.length)}/${photos.length})`
          );
        }

        // Step 4: Reverse geocode GPS coordinates
        const gpsPhotos = photos.filter(
          (p) => p.gps_latitude != null && p.gps_longitude != null
        );
        if (gpsPhotos.length > 0) {
          setEnrichmentStatus(`Geocoding ${gpsPhotos.length} photos...`);
          for (const photo of gpsPhotos) {
            try {
              const location = await reverseGeocode(
                photo.gps_latitude!,
                photo.gps_longitude!,
                ""
              );
              updatePhoto(photo.file_path, {
                city: location.city,
                country: location.country,
                region: location.region,
              });
            } catch (err) {
              console.error(`Geocoding failed: ${photo.file_path}`, err);
            }
          }
        }

        setEnrichmentStatus(null);

        // Signal that AI descriptions are available to generate (user must confirm)
        if (aiEnabled && geminiEndpoint) {
          setAiReady(true);
        }
      } catch (err) {
        console.error("Failed to load photos:", err);
        setLoading(false);
        setLoadingProgress(null);
        setEnrichmentStatus(null);
      }
    },
    [recursiveScan, aiEnabled, geminiEndpoint, setPhotos, updatePhoto, setLoading, setLoadingProgress, setEnrichmentStatus, setAiReady]
  );

  const generateAiDescriptions = useCallback(
    async () => {
      const photos = usePhotoStore.getState().photos;
      if (!geminiEndpoint) return;

      // Create a new abort controller for this run
      abortRef.current = new AbortController();
      const signal = abortRef.current.signal;

      setAiReady(false);
      setAiGenerating(true);
      setEnrichmentStatus("Generating AI descriptions...");

      // Filter to photos that need captioning
      const photosToCaption = photos.filter((p) => !p.ai_description);
      const alreadyCaptioned = photos.length - photosToCaption.length;
      const AI_CONCURRENCY = 4; // Balance speed vs Gemini rate limits
      let aiSuccessCount = 0;
      let aiFailCount = 0;

      for (let i = 0; i < photosToCaption.length; i += AI_CONCURRENCY) {
        if (signal.aborted) break;
        const batch = photosToCaption.slice(i, i + AI_CONCURRENCY);
        const completed = alreadyCaptioned + i + batch.length;
        setEnrichmentStatus(
          `Generating AI descriptions... (${completed}/${photos.length})` +
          (aiFailCount > 0 ? ` (${aiFailCount} failed)` : "")
        );

        const results = await Promise.allSettled(
          batch.map((photo) =>
            generateCaptionWithRotation(photo.file_path, geminiEndpoint)
          )
        );

        if (signal.aborted) break;

        for (let j = 0; j < batch.length; j++) {
          const result = results[j];
          if (result.status === "fulfilled") {
            updatePhoto(batch[j].file_path, {
              ai_description: result.value.caption,
              ai_rotation: result.value.rotation || null,
            });
            addAiCost(1);
            aiSuccessCount++;
          } else {
            aiFailCount++;
            console.error(`AI caption failed: ${batch[j].file_path}`, result.reason);
          }
        }
      }

      if (aiFailCount > 0) {
        console.warn(`[AI] ${aiSuccessCount} succeeded, ${aiFailCount} failed out of ${photosToCaption.length}`);
      }

      // Step 5: Face recognition (only if {people} token is in the template)
      const templatePattern = usePhotoStore.getState().templatePattern;
      const templateHasPeople = templatePattern.includes("{people}");
      if (!signal.aborted && templateHasPeople) {
        try {
          const dataDir = await appDataDir();
          const faces = await listFaces(dataDir);
          useFaceStore.getState().setFaces(faces);

          if (faces.length > 0) {
            const currentPhotos = usePhotoStore.getState().photos;
            const photosWithoutPeople = currentPhotos.filter(
              (p) => !p.detected_people || p.detected_people.length === 0
            );

            if (photosWithoutPeople.length > 0) {
              const FACE_CONCURRENCY = 4;
              for (let i = 0; i < photosWithoutPeople.length; i += FACE_CONCURRENCY) {
                if (signal.aborted) break;
                const batch = photosWithoutPeople.slice(i, i + FACE_CONCURRENCY);
                setEnrichmentStatus(
                  `Recognizing faces... (${i}/${photosWithoutPeople.length})`
                );

                const results = await Promise.allSettled(
                  batch.map((photo) =>
                    recognizeFaces(photo.file_path, dataDir, geminiEndpoint)
                  )
                );

                for (let j = 0; j < batch.length; j++) {
                  const result = results[j];
                  if (result.status === "fulfilled" && result.value.length > 0) {
                    updatePhoto(batch[j].file_path, { detected_people: result.value });
                  } else if (result.status === "rejected") {
                    console.error(`Face recognition failed: ${batch[j].file_path}`, result.reason);
                  }
                  addAiCost(1);
                }
              }
              setEnrichmentStatus(
                `Recognizing faces... (${photosWithoutPeople.length}/${photosWithoutPeople.length})`
              );
            }
          }
        } catch (err) {
          console.error("Face recognition step failed:", err);
        }
      }

      setAiGenerating(false);
      abortRef.current = null;

      setEnrichmentStatus(null);
      if (signal.aborted) {
        // Restore the banner so the user can resume
        setAiReady(true);
      }
    },
    [geminiEndpoint, updatePhoto, setEnrichmentStatus, setAiReady, setAiGenerating, addAiCost]
  );

  const cancelAiDescriptions = useCallback(() => {
    if (abortRef.current) {
      abortRef.current.abort();
    }
  }, []);

  return { loadPhotosFromFolder, generateAiDescriptions, cancelAiDescriptions };
}
