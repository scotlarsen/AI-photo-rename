import { useEffect, useState, useCallback, useMemo } from "react";
import { appDataDir } from "@tauri-apps/api/path";
import {
  listSubdirectories,
  scanFolder,
  generateThumbnail,
  listQuickLocations,
  type SubdirInfo,
  type QuickLocation,
} from "../../lib/tauri-commands";
import { useSettingsStore } from "../../stores/settingsStore";

interface FolderPickerModalProps {
  initialPath: string;
  onCancel: () => void;
  onSelect: (path: string) => void;
}

const PREVIEW_LIMIT = 60;

function shellIconFor(name: string): string {
  switch (name.toLowerCase()) {
    case "home":
      return "🏠";
    case "desktop":
      return "🖥️";
    case "documents":
      return "📄";
    case "pictures":
      return "🖼️";
    case "downloads":
      return "⬇️";
    default:
      return "📁";
  }
}

function iconFor(kind: string, name: string): string {
  switch (kind) {
    case "shell":
      return shellIconFor(name);
    case "onedrive":
      return "☁️";
    case "drive":
      return "💾";
    default:
      return "📁";
  }
}

function normalizePath(p: string): string {
  return p.replace(/\//g, "\\").replace(/\\+$/, "") || p;
}

function parentOf(path: string): string {
  const parts = path.split(/[/\\]/).filter(Boolean);
  if (parts.length === 0) return path;
  if (parts.length === 1 && /^[A-Za-z]:$/.test(parts[0])) {
    return path;
  }
  parts.pop();
  if (parts.length === 1 && /^[A-Za-z]:$/.test(parts[0])) {
    return parts[0] + "\\";
  }
  return parts.join("\\");
}

/// All ancestor paths between root and `path` (inclusive of every level
/// down to and including `path` itself), so we can pre-expand the tree.
function ancestorsOf(path: string): string[] {
  const out: string[] = [];
  let cur = normalizePath(path);
  while (cur) {
    out.push(cur);
    const next = parentOf(cur);
    if (next === cur) break;
    cur = next;
  }
  return out.reverse();
}

interface ChildrenState {
  status: "idle" | "loading" | "ready" | "error";
  list: SubdirInfo[];
}

interface TreeNodeProps {
  path: string;
  name: string;
  icon: string;
  level: number;
  photoCount?: number;
  currentPath: string;
  expanded: Set<string>;
  childrenByPath: Map<string, ChildrenState>;
  onToggle: (path: string) => void;
  onNavigate: (path: string) => void;
}

function TreeNode({
  path,
  name,
  icon,
  level,
  photoCount,
  currentPath,
  expanded,
  childrenByPath,
  onToggle,
  onNavigate,
}: TreeNodeProps) {
  const isOpen = expanded.has(path);
  const isSelected = normalizePath(currentPath) === normalizePath(path);
  const state = childrenByPath.get(path);
  const kids = state?.list ?? [];
  const hasKids = !state || state.status !== "ready" || kids.length > 0;

  return (
    <>
      <div
        className={`flex items-center gap-1 cursor-pointer text-sm border-l-2 ${
          isSelected
            ? "bg-blue-50 dark:bg-blue-900/30 border-blue-500"
            : "border-transparent hover:bg-gray-50 dark:hover:bg-gray-700/50"
        }`}
        style={{ paddingLeft: 4 + level * 14 }}
        onClick={() => {
          onNavigate(path);
          if (!isOpen) onToggle(path);
        }}
        title={path}
      >
        <button
          className="w-4 h-4 flex items-center justify-center text-gray-500 dark:text-gray-400 hover:text-gray-800 dark:hover:text-gray-200 shrink-0"
          onClick={(e) => {
            e.stopPropagation();
            onToggle(path);
          }}
          tabIndex={-1}
          aria-label={isOpen ? "Collapse" : "Expand"}
        >
          {hasKids ? (isOpen ? "▼" : "▶") : "·"}
        </button>
        <span className="shrink-0">{icon}</span>
        <span className="flex-1 truncate text-gray-800 dark:text-gray-200 py-1">
          {name}
        </span>
        {photoCount && photoCount > 0 ? (
          <span className="text-xs text-gray-500 dark:text-gray-400 shrink-0 pr-2">
            {photoCount}
          </span>
        ) : null}
      </div>
      {isOpen && (
        <>
          {state?.status === "loading" && (
            <div
              className="text-xs text-gray-400 italic py-1"
              style={{ paddingLeft: 22 + level * 14 }}
            >
              Loading…
            </div>
          )}
          {state?.status === "error" && (
            <div
              className="text-xs text-red-500 italic py-1"
              style={{ paddingLeft: 22 + level * 14 }}
            >
              (couldn't read)
            </div>
          )}
          {state?.status === "ready" && kids.length === 0 && (
            <div
              className="text-xs text-gray-400 italic py-1"
              style={{ paddingLeft: 22 + level * 14 }}
            >
              (empty)
            </div>
          )}
          {state?.status === "ready" &&
            kids.map((k) => (
              <TreeNode
                key={k.path}
                path={k.path}
                name={k.name}
                icon="📁"
                level={level + 1}
                photoCount={k.photo_count}
                currentPath={currentPath}
                expanded={expanded}
                childrenByPath={childrenByPath}
                onToggle={onToggle}
                onNavigate={onNavigate}
              />
            ))}
        </>
      )}
    </>
  );
}

export function FolderPickerModal({
  initialPath,
  onCancel,
  onSelect,
}: FolderPickerModalProps) {
  const { recursiveScan, setRecursiveScan } = useSettingsStore();
  const [path, setPath] = useState(initialPath || "");
  const [pathDraft, setPathDraft] = useState(initialPath || "");
  const [previews, setPreviews] = useState<Array<{ file: string; thumb: string }>>([]);
  const [photoCount, setPhotoCount] = useState(0);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [locations, setLocations] = useState<QuickLocation[]>([]);

  // Tree state
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const [childrenByPath, setChildrenByPath] = useState<Map<string, ChildrenState>>(
    new Map(),
  );

  // Load Quick Access roots once
  useEffect(() => {
    let cancelled = false;
    listQuickLocations()
      .then((list) => {
        if (!cancelled) setLocations(list);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, []);

  // Fetch children for a path on demand. Idempotent — caches results.
  const fetchChildren = useCallback(
    (p: string) => {
      setChildrenByPath((prev) => {
        if (prev.has(p) && prev.get(p)?.status !== "idle") return prev;
        const next = new Map(prev);
        next.set(p, { status: "loading", list: [] });
        return next;
      });
      listSubdirectories(p)
        .then((list) => {
          setChildrenByPath((prev) => {
            const next = new Map(prev);
            next.set(p, { status: "ready", list });
            return next;
          });
        })
        .catch(() => {
          setChildrenByPath((prev) => {
            const next = new Map(prev);
            next.set(p, { status: "error", list: [] });
            return next;
          });
        });
    },
    [],
  );

  const toggleExpand = useCallback(
    (p: string) => {
      setExpanded((prev) => {
        const next = new Set(prev);
        if (next.has(p)) next.delete(p);
        else next.add(p);
        return next;
      });
      fetchChildren(p);
    },
    [fetchChildren],
  );

  const navigateTo = useCallback(
    (newPath: string) => {
      const normalized = normalizePath(newPath);
      setPath(normalized);
      setPathDraft(normalized);
      // Expand ancestors so the destination is visible in the tree, and
      // make sure each ancestor's children are loaded.
      const chain = ancestorsOf(normalized);
      setExpanded((prev) => {
        const next = new Set(prev);
        for (const a of chain) next.add(a);
        return next;
      });
      for (const a of chain) fetchChildren(a);
    },
    [fetchChildren],
  );

  // Group roots by section (preserves backend order within each section)
  const grouped = useMemo(
    () => ({
      shell: locations.filter((l) => l.kind === "shell"),
      onedrive: locations.filter((l) => l.kind === "onedrive"),
      drive: locations.filter((l) => l.kind === "drive"),
    }),
    [locations],
  );

  // When initialPath changes (or first load), expand its ancestors
  useEffect(() => {
    if (!path) return;
    const chain = ancestorsOf(path);
    setExpanded((prev) => {
      const next = new Set(prev);
      for (const a of chain) next.add(a);
      return next;
    });
    for (const a of chain) fetchChildren(a);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [path, fetchChildren]);

  // Right-pane content: thumbnails for the current path
  useEffect(() => {
    if (!path) return;
    let cancelled = false;
    setLoading(true);
    setError(null);
    setPreviews([]);

    (async () => {
      try {
        const cacheDir = (await appDataDir()) + "/thumbnails";
        const scan = await scanFolder(path, false).catch(() => ({
          files: [],
          total_count: 0,
          skipped_count: 0,
        }));
        if (cancelled) return;
        setPhotoCount(scan.total_count);

        const sample = scan.files.slice(0, PREVIEW_LIMIT);
        if (sample.length === 0) {
          setLoading(false);
          return;
        }
        await Promise.all(
          sample.map((file) =>
            generateThumbnail(file, cacheDir)
              .then((thumb) => {
                if (cancelled) return;
                setPreviews((prev) => [...prev, { file, thumb }]);
              })
              .catch(() => {}),
          ),
        );
      } catch (e) {
        if (!cancelled) {
          setError(`Couldn't read folder: ${e}`);
          setPhotoCount(0);
        }
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();

    return () => {
      cancelled = true;
    };
  }, [path]);

  const onPathSubmit = () => {
    const next = pathDraft.trim();
    if (next && next !== path) navigateTo(next);
  };

  return (
    <div className="fixed inset-0 bg-black/50 flex items-center justify-center z-50">
      <div className="bg-white dark:bg-gray-800 rounded-lg shadow-xl w-[min(960px,92vw)] h-[min(720px,88vh)] flex flex-col">
        {/* Header */}
        <div className="px-4 py-3 border-b border-gray-200 dark:border-gray-700 flex items-center gap-2">
          <h3 className="text-base font-semibold text-gray-900 dark:text-white shrink-0">
            Select Photo Folder
          </h3>
          <button
            onClick={() => navigateTo(parentOf(path))}
            disabled={!path || parentOf(path) === path}
            className="ml-2 px-2 py-1 text-sm text-gray-600 dark:text-gray-300 hover:bg-gray-100 dark:hover:bg-gray-700 rounded disabled:opacity-40 disabled:cursor-not-allowed"
            title="Go up one folder"
          >
            ↑ Up
          </button>
          <input
            type="text"
            value={pathDraft}
            onChange={(e) => setPathDraft(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") onPathSubmit();
              if (e.key === "Escape") setPathDraft(path);
            }}
            onBlur={onPathSubmit}
            className="flex-1 px-3 py-1.5 text-sm font-mono bg-gray-50 dark:bg-gray-900 border border-gray-300 dark:border-gray-600 rounded text-gray-700 dark:text-gray-200"
            placeholder="C:\path\to\photos"
            spellCheck={false}
          />
        </div>

        {/* Body */}
        <div className="flex-1 min-h-0 flex">
          {/* Sidebar tree */}
          <div className="w-72 shrink-0 border-r border-gray-200 dark:border-gray-700 overflow-y-auto py-1">
            {grouped.shell.length > 0 && (
              <>
                <div className="px-3 pt-2 pb-1 text-[11px] font-semibold text-gray-500 dark:text-gray-400 uppercase tracking-wide">
                  Quick Access
                </div>
                {grouped.shell.map((l) => (
                  <TreeNode
                    key={l.path}
                    path={l.path}
                    name={l.name}
                    icon={iconFor(l.kind, l.name)}
                    level={0}
                    currentPath={path}
                    expanded={expanded}
                    childrenByPath={childrenByPath}
                    onToggle={toggleExpand}
                    onNavigate={navigateTo}
                  />
                ))}
              </>
            )}

            {grouped.onedrive.length > 0 && (
              <>
                <div className="px-3 pt-3 pb-1 text-[11px] font-semibold text-gray-500 dark:text-gray-400 uppercase tracking-wide">
                  OneDrive
                </div>
                {grouped.onedrive.map((l) => (
                  <TreeNode
                    key={l.path}
                    path={l.path}
                    name={l.name}
                    icon={iconFor(l.kind, l.name)}
                    level={0}
                    currentPath={path}
                    expanded={expanded}
                    childrenByPath={childrenByPath}
                    onToggle={toggleExpand}
                    onNavigate={navigateTo}
                  />
                ))}
              </>
            )}

            {grouped.drive.length > 0 && (
              <>
                <div className="px-3 pt-3 pb-1 text-[11px] font-semibold text-gray-500 dark:text-gray-400 uppercase tracking-wide">
                  This PC
                </div>
                {grouped.drive.map((l) => (
                  <TreeNode
                    key={l.path}
                    path={l.path}
                    name={l.name}
                    icon={iconFor(l.kind, l.name)}
                    level={0}
                    currentPath={path}
                    expanded={expanded}
                    childrenByPath={childrenByPath}
                    onToggle={toggleExpand}
                    onNavigate={navigateTo}
                  />
                ))}
              </>
            )}
          </div>

          {/* Right pane: thumbnails */}
          <div className="flex-1 min-w-0 overflow-y-auto p-3">
            <div className="text-xs text-gray-500 dark:text-gray-400 mb-2">
              {error ? (
                <span className="text-red-600 dark:text-red-400">{error}</span>
              ) : photoCount > 0 ? (
                <>
                  {photoCount} photo{photoCount === 1 ? "" : "s"} in this folder
                  {photoCount > PREVIEW_LIMIT && (
                    <> — showing first {PREVIEW_LIMIT}</>
                  )}
                </>
              ) : loading ? (
                "Loading…"
              ) : (
                "No photos in this folder"
              )}
            </div>
            {previews.length > 0 ? (
              <div className="grid grid-cols-3 gap-2">
                {previews.map((p) => (
                  <div
                    key={p.file}
                    className="bg-gray-100 dark:bg-gray-700 rounded overflow-hidden"
                    title={p.file.split(/[/\\]/).pop()}
                  >
                    <div className="aspect-[4/3]">
                      <img
                        src={p.thumb}
                        alt=""
                        className="w-full h-full object-cover"
                      />
                    </div>
                    <div className="px-1.5 py-1 text-[11px] text-gray-700 dark:text-gray-300 truncate">
                      {p.file.split(/[/\\]/).pop()}
                    </div>
                  </div>
                ))}
              </div>
            ) : (
              !loading &&
              !error &&
              photoCount === 0 && (
                <div className="text-sm text-gray-400 dark:text-gray-500 italic mt-4">
                  Pick a folder on the left, or type a path above.
                </div>
              )
            )}
          </div>
        </div>

        {/* Footer */}
        <div className="px-4 py-3 border-t border-gray-200 dark:border-gray-700 flex items-center justify-between gap-3">
          <div className="flex items-center gap-3 min-w-0">
            <label
              className="flex items-center gap-2 text-xs text-gray-600 dark:text-gray-300 cursor-pointer shrink-0"
              title="When checked, photos inside subdirectories of the selected folder are also loaded"
            >
              <input
                type="checkbox"
                checked={recursiveScan}
                onChange={(e) => setRecursiveScan(e.target.checked)}
                className="w-4 h-4 rounded border-gray-300 text-blue-600"
              />
              Include subfolders
            </label>
            <span className="text-xs text-gray-500 dark:text-gray-400 truncate font-mono">
              {path}
            </span>
          </div>
          <div className="flex gap-2 shrink-0 ml-3">
            <button
              onClick={onCancel}
              className="px-4 py-2 text-sm font-medium text-gray-700 dark:text-gray-200 bg-gray-100 dark:bg-gray-700 hover:bg-gray-200 dark:hover:bg-gray-600 rounded-md"
            >
              Cancel
            </button>
            <button
              onClick={() => onSelect(path)}
              disabled={!path}
              className="px-4 py-2 text-sm font-medium text-white bg-blue-600 hover:bg-blue-700 rounded-md disabled:opacity-50 disabled:cursor-not-allowed"
            >
              Use this folder
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
