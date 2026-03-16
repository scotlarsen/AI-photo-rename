import { useRef, useCallback } from "react";
import { usePhotoStore } from "../../stores/photoStore";
import { TokenPicker } from "./TokenPicker";
import { TemplatePreview } from "./TemplatePreview";

export function TemplateEditor() {
  const { templatePattern, setTemplatePattern, photos } = usePhotoStore();
  const inputRef = useRef<HTMLInputElement>(null);

  const insertTokenAtCursor = useCallback(
    (token: string) => {
      const input = inputRef.current;
      const tokenText = `{${token}}`;
      if (input) {
        const start = input.selectionStart ?? templatePattern.length;
        const end = input.selectionEnd ?? templatePattern.length;
        const newValue =
          templatePattern.slice(0, start) + tokenText + templatePattern.slice(end);
        setTemplatePattern(newValue);
        // Restore cursor position after the inserted token
        requestAnimationFrame(() => {
          const newPos = start + tokenText.length;
          input.setSelectionRange(newPos, newPos);
          input.focus();
        });
      } else {
        setTemplatePattern(templatePattern + tokenText);
      }
    },
    [templatePattern, setTemplatePattern]
  );

  return (
    <div className="bg-white border border-gray-200 rounded-lg p-4 mx-6 mb-4">
      <h3 className="text-sm font-semibold text-gray-700 mb-3">
        Naming Template
      </h3>

      <div className="flex gap-3">
        {/* Template input */}
        <div className="flex-1">
          <input
            ref={inputRef}
            type="text"
            value={templatePattern}
            onChange={(e) => setTemplatePattern(e.target.value)}
            className="w-full px-3 py-2 border border-gray-300 rounded-md text-sm font-mono focus:outline-none focus:ring-2 focus:ring-blue-500 focus:border-blue-500"
            placeholder="{date}_{location}_{description}.{ext}"
          />

          {/* Token picker */}
          <TokenPicker onInsertToken={insertTokenAtCursor} />
        </div>

        {/* Live preview */}
        {photos.length > 0 && (
          <div className="w-80">
            <TemplatePreview
              pattern={templatePattern}
              photo={photos[0]}
            />
          </div>
        )}
      </div>
    </div>
  );
}
