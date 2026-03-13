import { useCallback } from "react";
import { usePhotoStore } from "../stores/photoStore";
import { useSettingsStore } from "../stores/settingsStore";
import {
  scanFolder,
  extractMetadata,
  generateThumbnail,
  reverseGeocode,
  generateCaption,
} from "../lib/tauri-commands";
import { appDataDir } from "@tauri-apps/api/path";

export function usePhotos() {
  const {
    setPhotos,
    updatePhoto,
    setLoading,
    setLoadingProgress,
  } = usePhotoStore();
  const { recursiveScan, aiEnabled, geminiEndpoint } = useSettingsStore();

  const loadPhotosFromFolder = useCallback(
    async (folderPath: string) => {
      setLoading(true);
      setLoadingProgress({ current: 0, total: 0 });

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

        setPhotos(photos);

        // Step 3: Generate thumbnails in background
        const cacheDir = (await appDataDir()) + "/thumbnails";
        for (const photo of photos) {
          try {
            const thumbPath = await generateThumbnail(photo.file_path, cacheDir);
            updatePhoto(photo.file_path, { thumbnail_path: thumbPath });
          } catch (err) {
            console.error(`Thumbnail failed: ${photo.file_path}`, err);
          }
        }

        // Step 4: Reverse geocode GPS coordinates
        for (const photo of photos) {
          if (photo.gps_latitude != null && photo.gps_longitude != null) {
            try {
              // TODO: Use bundled geonames.db path once built
              const location = await reverseGeocode(
                photo.gps_latitude,
                photo.gps_longitude,
                "" // Will be set to resource path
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

        // Step 5: Generate AI captions if enabled
        if (aiEnabled && geminiEndpoint) {
          for (const photo of photos) {
            try {
              const caption = await generateCaption(
                photo.file_path,
                geminiEndpoint
              );
              updatePhoto(photo.file_path, { ai_description: caption });
            } catch (err) {
              console.error(`AI caption failed: ${photo.file_path}`, err);
            }
          }
        }
      } catch (err) {
        console.error("Failed to load photos:", err);
      } finally {
        setLoading(false);
        setLoadingProgress(null);
      }
    },
    [recursiveScan, aiEnabled, geminiEndpoint, setPhotos, updatePhoto, setLoading, setLoadingProgress]
  );

  return { loadPhotosFromFolder };
}
