import { AVAILABLE_TOKENS } from "../../types/template";

interface TokenPickerProps {
  onInsertToken: (token: string) => void;
}

const CATEGORY_LABELS: Record<string, string> = {
  date: "Date/Time",
  camera: "Camera",
  location: "Location",
  ai: "AI",
  file: "File",
};

export function TokenPicker({ onInsertToken }: TokenPickerProps) {
  const categories = [...new Set(AVAILABLE_TOKENS.map((t) => t.category))];

  return (
    <div className="mt-2 flex flex-wrap gap-1">
      {categories.map((category) => (
        <div key={category} className="flex items-center gap-1 mr-3">
          <span className="text-xs text-gray-400 mr-1">
            {CATEGORY_LABELS[category]}:
          </span>
          {AVAILABLE_TOKENS.filter((t) => t.category === category).map(
            (token) => (
              <button
                key={token.name}
                onClick={() => onInsertToken(token.name)}
                title={token.description}
                className="px-2 py-0.5 text-xs font-mono bg-gray-100 text-gray-700 rounded hover:bg-blue-100 hover:text-blue-700 transition-colors"
              >
                {token.label}
              </button>
            )
          )}
        </div>
      ))}
    </div>
  );
}
