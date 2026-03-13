import type { PhotoMetadata } from "../../types/photo";
import { usePhotoStore } from "../../stores/photoStore";
import { convertFileSrc } from "@tauri-apps/api/core";

interface PhotoCardProps {
  photo: PhotoMetadata;
}

export function PhotoCard({ photo }: PhotoCardProps) {
  const { selectedPhotos, togglePhotoSelection } = usePhotoStore();
  const isSelected = selectedPhotos.has(photo.file_path);

  const thumbnailSrc = photo.thumbnail_path
    ? convertFileSrc(photo.thumbnail_path)
    : null;

  return (
    <div
      className={`relative rounded-lg overflow-hidden border-2 cursor-pointer transition-all hover:shadow-md ${
        isSelected
          ? "border-blue-500 ring-2 ring-blue-200"
          : "border-gray-200 hover:border-gray-300"
      }`}
      onClick={() => togglePhotoSelection(photo.file_path)}
    >
      {/* Thumbnail */}
      <div className="aspect-[4/3] bg-gray-100 flex items-center justify-center">
        {thumbnailSrc ? (
          <img
            src={thumbnailSrc}
            alt={photo.file_name}
            className="w-full h-full object-cover"
            loading="lazy"
          />
        ) : (
          <div className="text-4xl text-gray-300">📷</div>
        )}
      </div>

      {/* Selection checkbox */}
      <div className="absolute top-2 left-2">
        <div
          className={`w-5 h-5 rounded border-2 flex items-center justify-center transition-colors ${
            isSelected
              ? "bg-blue-500 border-blue-500"
              : "bg-white/80 border-gray-400"
          }`}
        >
          {isSelected && (
            <svg className="w-3 h-3 text-white" fill="currentColor" viewBox="0 0 20 20">
              <path
                fillRule="evenodd"
                d="M16.707 5.293a1 1 0 010 1.414l-8 8a1 1 0 01-1.414 0l-4-4a1 1 0 011.414-1.414L8 12.586l7.293-7.293a1 1 0 011.414 0z"
                clipRule="evenodd"
              />
            </svg>
          )}
        </div>
      </div>

      {/* Info overlay */}
      <div className="p-2 bg-white">
        <p className="text-xs font-medium text-gray-800 truncate" title={photo.file_name}>
          {photo.file_name}
        </p>
        <div className="flex items-center gap-2 mt-1 text-xs text-gray-500">
          {photo.date_taken && <span>{photo.date_taken}</span>}
          {photo.city && (
            <span className="truncate">
              {photo.city}{photo.country ? `, ${photo.country}` : ""}
            </span>
          )}
        </div>
        {photo.ai_description && (
          <p className="text-xs text-blue-600 mt-1 truncate italic">
            {photo.ai_description}
          </p>
        )}
      </div>
    </div>
  );
}
