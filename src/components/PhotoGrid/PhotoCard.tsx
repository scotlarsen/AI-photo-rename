import type { PhotoMetadata } from "../../types/photo";
import { usePhotoStore } from "../../stores/photoStore";

interface PhotoCardProps {
  photo: PhotoMetadata;
}

export function PhotoCard({ photo }: PhotoCardProps) {
  const { selectedPhotos, togglePhotoSelection } = usePhotoStore();
  const isSelected = selectedPhotos.has(photo.file_path);

  // thumbnail_path is now a base64 data URL from the Rust backend
  const imageSrc = photo.thumbnail_path || null;

  return (
    <div
      className={`relative rounded-lg overflow-hidden border-2 cursor-pointer transition-all hover:shadow-md ${
        isSelected
          ? "border-blue-500 ring-2 ring-blue-200"
          : "border-gray-200 dark:border-gray-600 hover:border-gray-300 dark:hover:border-gray-500"
      }`}
      onClick={() => togglePhotoSelection(photo.file_path)}
    >
      {/* Thumbnail */}
      <div className="aspect-[4/3] bg-gray-100 dark:bg-gray-700 flex items-center justify-center">
        {imageSrc ? (
          <img
            src={imageSrc}
            alt={photo.file_name}
            className="w-full h-full object-cover"
            loading="lazy"
          />
        ) : (
          <div className="flex flex-col items-center text-gray-400 dark:text-gray-500">
            <svg className="w-8 h-8 mb-1" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={1.5} d="M2.25 15.75l5.159-5.159a2.25 2.25 0 013.182 0l5.159 5.159m-1.5-1.5l1.409-1.409a2.25 2.25 0 013.182 0l2.909 2.909M3.75 21h16.5A2.25 2.25 0 0022.5 18.75V5.25A2.25 2.25 0 0020.25 3H3.75A2.25 2.25 0 001.5 5.25v13.5A2.25 2.25 0 003.75 21z" />
            </svg>
            <span className="text-xs">Loading...</span>
          </div>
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
      <div className="p-2 bg-white dark:bg-gray-800">
        <p className="text-xs font-medium text-gray-800 dark:text-gray-200 truncate" title={photo.file_name}>
          {photo.file_name}
        </p>
        <div className="flex items-center gap-2 mt-1 text-xs text-gray-500 dark:text-gray-400">
          {photo.date_taken && <span>{photo.date_taken}</span>}
          {photo.city && (
            <span className="truncate">
              {photo.city}{photo.country ? `, ${photo.country}` : ""}
            </span>
          )}
        </div>
        {photo.ai_description && (
          <p className="text-xs text-blue-600 dark:text-blue-400 mt-1 truncate italic">
            {photo.ai_description}
          </p>
        )}
      </div>
    </div>
  );
}
