import type { PhotoMetadata } from "../../types/photo";
import { renderTemplate } from "../../lib/template-engine";

interface TemplatePreviewProps {
  pattern: string;
  photo: PhotoMetadata;
}

export function TemplatePreview({ pattern, photo }: TemplatePreviewProps) {
  const preview = renderTemplate(pattern, photo, 1);

  return (
    <div className="bg-gray-50 border border-gray-200 rounded-md p-3">
      <p className="text-xs text-gray-500 mb-1">Preview:</p>
      <p className="text-sm font-mono text-gray-800 break-all">{preview}</p>
      <p className="text-xs text-gray-400 mt-1">
        from: {photo.file_name}
      </p>
    </div>
  );
}
