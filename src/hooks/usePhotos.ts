import { useCallback, useRef } from "react";
import { usePhotoStore } from "../stores/photoStore";
import { useSettingsStore } from "../stores/settingsStore";
import {
  scanFolder,
  extractMetadataBatch,
  generateThumbnail,
  reverseGeocode,
  generateCaptionWithRotation,
  getPeopleForPhoto,
} from "../lib/tauri-commands";
import { appDataDir } from "@tauri-apps/api/path";
import type { PhotoMetadata } from "../types/photo";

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
  // Separate controller for the load pipeline so cancelling a folder load
  // doesn't tear down an in-flight AI generation run (or vice versa).
  const loadAbortRef = useRef<AbortController | null>(null);

  const loadPhotosFromFolder = useCallback(
    async (folderPath: string) => {
      // If a previous load is still running, abort it before starting a new
      // one — otherwise the two loops race to write the photo store.
      if (loadAbortRef.current) loadAbortRef.current.abort();
      loadAbortRef.current = new AbortController();
      const signal = loadAbortRef.current.signal;

      setLoading(true);
      setLoadingProgress({ current: 0, total: 0 });
      setAiReady(false);

      try {
        // Step 1: Scan folder for image files
        const result = await scanFolder(folderPath, recursiveScan);
        if (signal.aborted) return;
        setLoadingProgress({ current: 0, total: result.total_count });

        // Step 2: Extract metadata in batches (single exiftool process per batch)
        const photos: PhotoMetadata[] = [];
        const METADATA_BATCH_SIZE = 50;
        for (let i = 0; i < result.files.length; i += METADATA_BATCH_SIZE) {
          if (signal.aborted) break;
          const batchPaths = result.files.slice(i, i + METADATA_BATCH_SIZE);
          try {
            const batchResults = await extractMetadataBatch(batchPaths);
            for (const res of batchResults) {
              if (res != null) {
                photos.push(res);
              }
            }
          } catch (err) {
            console.error(`Failed to extract metadata batch starting at ${i}:`, err);
          }
          setLoadingProgress({ current: Math.min(i + METADATA_BATCH_SIZE, result.files.length), total: result.total_count });
        }

        // Show photo grid with whatever we got. On cancel this is the partial
        // set; on completion it's everything.
        setPhotos(photos);
        setLoading(false);
        setLoadingProgress(null);
        if (signal.aborted) return;

        // --- Background enrichment (thumbnails, geocoding) ---

        // Step 3: Generate thumbnails (concurrent batches for speed)
        setEnrichmentStatus("Generating thumbnails...");
        const cacheDir = (await appDataDir()) + "/thumbnails";
        const THUMB_CONCURRENCY = 8;
        for (let i = 0; i < photos.length; i += THUMB_CONCURRENCY) {
          if (signal.aborted) break;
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
        if (signal.aborted) {
          setEnrichmentStatus(null);
          return;
        }

        // Step 4: Reverse geocode GPS coordinates
        const gpsPhotos = photos.filter(
          (p) => p.gps_latitude != null && p.gps_longitude != null
        );
        if (gpsPhotos.length > 0) {
          setEnrichmentStatus(`Geocoding ${gpsPhotos.length} photos...`);
          for (const photo of gpsPhotos) {
            if (signal.aborted) break;
            try {
              const location = await reverseGeocode(
                photo.gps_latitude!,
                photo.gps_longitude!,
                ""
              );
              updatePhoto(photo.file_path, {
                city: location.city.slice(0, 8),
                country: location.country_code,
                region: location.region,
              });
            } catch (err) {
              console.error(`Geocoding failed: ${photo.file_path}`, err);
            }
          }
        }

        setEnrichmentStatus(null);

        // Signal that AI descriptions are available to generate (user must confirm)
        if (!signal.aborted && aiEnabled && geminiEndpoint) {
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

  const cancelLoadingPhotos = useCallback(() => {
    if (loadAbortRef.current) {
      loadAbortRef.current.abort();
    }
    // The in-flight scanFolder call can't actually be cancelled (it's a
    // single Tauri invoke), but every loop after it checks the signal and
    // bails. Reset the UI so the user isn't stuck looking at a spinner.
    setLoading(false);
    setLoadingProgress(null);
    setEnrichmentStatus(null);
  }, [setLoading, setLoadingProgress, setEnrichmentStatus]);

  const generateAiDescriptions = useCallback(
    async (onlyPhotos?: PhotoMetadata[]) => {
      const photos = onlyPhotos || usePhotoStore.getState().photos;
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
      const transientFailures: string[] = [];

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
            const reason = String(result.reason ?? "");
            // Errors prefixed with "TRANSIENT: " are retry-exhausted upstream
            // overload failures — track them so the user can retry later.
            if (reason.includes("TRANSIENT: ")) {
              transientFailures.push(batch[j].file_path);
            }
            console.error(`AI caption failed: ${batch[j].file_path}`, result.reason);
          }
        }
      }

      if (aiFailCount > 0) {
        console.warn(
          `[AI] ${aiSuccessCount} succeeded, ${aiFailCount} failed out of ${photosToCaption.length}` +
            (transientFailures.length > 0
              ? ` (${transientFailures.length} transient — can retry)`
              : ""),
        );
      }

      // Surface transient failures to the UI (unioned with any pre-existing
      // ones that weren't retried this run, then de-duplicated).
      if (!signal.aborted) {
        const prior = usePhotoStore.getState().transientlyFailedPaths;
        const succeededThisRun = new Set(
          photosToCaption
            .filter((p) => usePhotoStore.getState().photos.find((q) => q.file_path === p.file_path)?.ai_description)
            .map((p) => p.file_path),
        );
        const kept = prior.filter((p) => !succeededThisRun.has(p));
        const merged = Array.from(new Set([...kept, ...transientFailures]));
        usePhotoStore.getState().setTransientlyFailedPaths(merged);
      }

      // Step 5: Populate {people} token from the cluster DB lookup.
      // No Gemini call here — this is a pure local SQL join that returns
      // whatever labels the user already assigned during Organize Faces.
      // Photos never scanned yield an empty list, which is the correct
      // behavior for the `{people}` token.
      const templatePattern = usePhotoStore.getState().templatePattern;
      const templateHasPeople = templatePattern.includes("{people}");
      if (!signal.aborted && templateHasPeople) {
        try {
          const dataDir = await appDataDir();
          const currentPhotos = onlyPhotos || usePhotoStore.getState().photos;
          const photosWithoutPeople = currentPhotos.filter(
            (p) => !p.detected_people || p.detected_people.length === 0
          );
          if (photosWithoutPeople.length > 0) {
            const LOOKUP_CONCURRENCY = 16; // pure SQL, cheap
            for (let i = 0; i < photosWithoutPeople.length; i += LOOKUP_CONCURRENCY) {
              if (signal.aborted) break;
              const batch = photosWithoutPeople.slice(i, i + LOOKUP_CONCURRENCY);
              setEnrichmentStatus(
                `Looking up people... (${i}/${photosWithoutPeople.length})`
              );
              const results = await Promise.allSettled(
                batch.map((photo) => getPeopleForPhoto(photo.file_path, dataDir))
              );
              for (let j = 0; j < batch.length; j++) {
                const r = results[j];
                if (r.status === "fulfilled" && r.value.length > 0) {
                  updatePhoto(batch[j].file_path, { detected_people: r.value });
                }
              }
            }
            setEnrichmentStatus(
              `Looking up people... (${photosWithoutPeople.length}/${photosWithoutPeople.length})`
            );
          }
        } catch (err) {
          console.error("People lookup step failed:", err);
        }
      }

      setAiGenerating(false);
      abortRef.current = null;

      setEnrichmentStatus(null);
      // Restore the banner. On abort the user can resume; on success the
      // banner re-renders as a "re-Generate" affordance (RenamePreview
      // decides the label based on whether photos already have captions).
      setAiReady(true);
    },
    [geminiEndpoint, updatePhoto, setEnrichmentStatus, setAiReady, setAiGenerating, addAiCost]
  );

  const cancelAiDescriptions = useCallback(() => {
    if (abortRef.current) {
      abortRef.current.abort();
    }
  }, []);

  return { loadPhotosFromFolder, cancelLoadingPhotos, generateAiDescriptions, cancelAiDescriptions };
}
