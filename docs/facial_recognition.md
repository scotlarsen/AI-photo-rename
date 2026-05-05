# Face Recognition Redesign — Cluster-First Workflow

## Goal

Replace the current inline "save a face while renaming" flow with a dedicated
**Organize Faces** step that runs once per batch and produces strong `{people}`
tokens for the AI-powered rename.

User journey:

1. Select 10–500+ photos → click **Organize Faces**
2. App shows **estimated scan time** and cost; user confirms
3. Backend scans every photo, extracts every face, computes embeddings
4. Faces auto-match against existing labeled clusters (known people appear filled in)
5. Remaining faces auto-cluster into unlabeled groups
6. User reviews clusters — drags faces between clusters, merges/splits, removes
   non-faces, types a label per cluster
7. Clusters persist locally **and sync to cloud** so labeled people follow the user across devices
8. Rename preview pulls names via O(1) lookup — no re-recognition

## Key insight: detection identity ≙ rename identity

During scan we *know* which photo each detected face came from — we cropped it
out of that file. Each detection gets a stable UUID (the "checksum" the user
asked for: `FaceDetection.id`). That UUID is the bridge between clustering and
rename. Rename becomes a pure join:

```
photo_path → [detection_id, ...] → [cluster_id, ...] → [label, ...]
```

No embedding math at rename time. Fuzzy matching only happens during **scan**
(new detections ↔ known clusters), never during rename. This eliminates the
entire second-pass `recognize_faces` path for photos already in the clustered
set.

## Data model (local cache + cloud source of truth)

Local SQLite at `{face_library}/clusters.db` (rusqlite already a dep) acts as a
**hot cache** and offline store. Cloud Supabase Postgres is the **source of
truth** for cross-device persistence — this matches the project's existing
decision to store face embeddings and crops encrypted in Supabase, gated on
biometric consent and a paid tier.

```sql
CREATE TABLE detections (
    id            TEXT PRIMARY KEY,      -- UUID, stable across sessions and devices
    photo_hash    TEXT NOT NULL,         -- content hash; stable across devices
    photo_path    TEXT NOT NULL,         -- local-only, not synced
    bbox_x        REAL NOT NULL,
    bbox_y        REAL NOT NULL,
    bbox_w        REAL NOT NULL,
    bbox_h        REAL NOT NULL,
    crop_path     TEXT NOT NULL,         -- local cache path; cloud has blob ref
    embedding     BLOB NOT NULL,         -- 512 × f32 = 2048 bytes
    category      TEXT NOT NULL,         -- male | female | pet
    cluster_id    TEXT,                  -- FK → clusters.id, nullable = orphaned
    detected_at   TEXT NOT NULL,
    synced_at     TEXT,                  -- null = dirty, needs push
    UNIQUE(photo_hash, bbox_x, bbox_y, bbox_w, bbox_h)
);
CREATE INDEX idx_detections_photo_path ON detections(photo_path);
CREATE INDEX idx_detections_photo_hash ON detections(photo_hash);
CREATE INDEX idx_detections_cluster    ON detections(cluster_id);
CREATE INDEX idx_detections_dirty      ON detections(synced_at);

CREATE TABLE clusters (
    id            TEXT PRIMARY KEY,      -- UUID
    label         TEXT,                  -- null = unlabeled
    person_id     TEXT,                  -- FK → face library person_id once labeled
    category      TEXT NOT NULL,
    centroid      BLOB NOT NULL,         -- 512 × f32
    member_count  INTEGER NOT NULL,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL,
    synced_at     TEXT
);
```

Why SQLite over JSON:
- 500 photos × ~2 faces = ~1500 rows × 2 KB embedding = ~3 MB; JSON would
  rewrite the whole file on every drag-drop. SQLite does row-level updates.
- Index on `photo_path` makes the rename-time lookup trivial.
- The library manifest stays JSON (small, human-inspectable, already mutexed).

## Photo identity across devices

`photo_path` is device-local and useless for cross-device sync. Each detection
row carries a **`photo_hash`** — xxHash3 of the file's content bytes, ~1 GB/s
so essentially free next to a Gemini call. Same photo on two devices ⇒ same
hash ⇒ rows match up without re-scanning.

- Compute during scan, cache on `PhotoMetadata` so rename preview can reuse
- `get_people_for_photo(photo_path)` resolves path → hash → detections → labels
- If device B has a photo that device A already scanned, all cluster/label
  work on A is instantly available on B (no re-detection, no re-embedding)

xxHash3 chosen over SHA-256 because collision resistance isn't security-
critical here — we're joining user-owned photos to their own face metadata.

## Cloud sync (Supabase)

### What lives where

| Data | Local (SQLite) | Cloud (Postgres) | Cloud (Storage bucket) |
|---|---|---|---|
| Detection rows (hash, bbox, embedding) | ✓ cache | ✓ source of truth | — |
| Cluster rows (centroid, label, person_id) | ✓ cache | ✓ source of truth | — |
| Face crop images | ✓ cache (hot) | — | ✓ encrypted, lazy-fetched |
| `photo_path` | ✓ only | — (device-specific) | — |
| Face library (existing `manifest.json`) | ✓ cache | ✓ `face_library` table | ✓ crop images |

### Postgres schema (mirrors SQLite, adds `user_id` and pgvector)

```sql
create extension if not exists vector;

create table face_detections (
    id            uuid primary key,
    user_id       uuid not null references auth.users(id),
    photo_hash    text not null,
    bbox          numeric[4] not null,
    crop_ref      text not null,              -- Storage bucket path
    embedding     vector(512) not null,        -- pgvector for future server-side search
    category      text not null,
    cluster_id    uuid references face_clusters(id) on delete set null,
    detected_at   timestamptz not null default now(),
    updated_at    timestamptz not null default now()
);
create index on face_detections (user_id, photo_hash);
create index on face_detections using ivfflat (embedding vector_cosine_ops);

create table face_clusters (
    id            uuid primary key,
    user_id       uuid not null references auth.users(id),
    label         text,
    person_id     uuid,
    category      text not null,
    centroid      vector(512) not null,
    member_count  int not null,
    created_at    timestamptz not null default now(),
    updated_at    timestamptz not null default now()
);

-- RLS: every row scoped to auth.uid()
alter table face_detections enable row level security;
alter table face_clusters   enable row level security;
create policy "own rows" on face_detections using (user_id = auth.uid());
create policy "own rows" on face_clusters   using (user_id = auth.uid());
```

### Sync protocol

- **Pull on login / app start**: `select * where updated_at > last_sync_at`
  for both tables. Apply to local SQLite.
- **Push on local change**: mark row `synced_at = null` on mutation; a
  background worker flushes dirty rows in batches of 50 every few seconds,
  retries with exponential backoff on network error.
- **Offline-first**: all operations work on local SQLite immediately; sync is
  eventual. Scanning works fully offline (embedding server can be local).
- **Crop upload**: after scan, crops are uploaded to a user-scoped folder in
  Supabase Storage (`face-crops/{user_id}/{detection_id}.jpg`). On another
  device, crops are downloaded lazily when the Cluster Review panel renders
  them, cached locally by `detection_id`.
- **Conflict resolution**: last-write-wins using `updated_at`. Detections are
  effectively append-only (label/cluster changes are rare) so true conflicts
  are unlikely.
- **Deletion**: soft-delete via `deleted_at` column (not shown above, add
  before build) so sync can propagate removals.

### Encryption

Supabase Storage provides encryption at rest by default. For the Postgres
rows holding embeddings — biometric data under GDPR/BIPA — add a second layer:
client-side AES-GCM with a key derived from the user's password + a
per-account salt (PBKDF2). Embeddings are encrypted before insert, decrypted
after select. The Storage crops follow the same pattern. This is called out
explicitly in [project_face_recognition.md](../CLAUDE.md) ("encrypted storage
in Supabase") and is required for biometric consent compliance.

### Gating

- Biometric consent flag must be set on the user's profile before any sync
  happens (local-only mode otherwise, but the whole face feature is gated
  behind a paid tier anyway)
- Cluster labeling respects the 15-face library cap per the standard tier;
  unlabeled clusters don't count

## Pre-scan estimate

Before the scan runs, show a modal:

```
  Organize Faces
  ──────────────────────────────────────
  247 photos selected
  Estimated time:   3–5 minutes
  Estimated cost:   ~$0.08  (Gemini API)
  Will sync to:     your account (3 devices)

  [ Cancel ]  [ Start scan ]
```

### How the estimate is computed

Maintain an EWMA (α = 0.3) in the user's settings of three metrics from the
last N scans:

- `detection_ms_per_photo` (Gemini detect call)
- `embedding_ms_per_face` (InsightFace call)
- `faces_per_photo` (observed)

Estimate formula:

```
total_seconds = photos * (detection_ms + faces_per_photo * embedding_ms)
              / concurrency / 1000
```

- `concurrency`: current scan worker count (4 by default, tunable)
- Displayed as a ±30% range to acknowledge variance
- Cost estimate: `photos * gemini_cost_per_call` (Gemini Flash pricing is a
  known constant)

### First-run calibration

On the very first scan (no EWMA history):

1. Process **the first 10 photos** as a calibration batch
2. Measure actual per-photo and per-face times
3. Show a transient "Calibrating… 3 of 10" indicator
4. After 10, pause briefly and show the full-batch estimate with a
   **[ Continue ] [ Cancel ]** prompt — user can bail if the projected time
   is unacceptable
5. On continue, resume with the remaining photos

### Live refinement during scan

The progress UI continuously recomputes ETA from observed per-photo time as
the scan runs, so a slow network or large-file batch updates the estimate in
real time.

## Backend (Rust) — new commands

All live in a new `src-tauri/src/services/face_clustering.rs`:

| Command | Purpose |
|---|---|
| `scan_and_embed_photos(paths, force) -> Vec<FaceDetection>` | Detect (Gemini) + embed (InsightFace) every face in every photo. Idempotent via the UNIQUE key; skip photos already in `detections` unless `force=true`. |
| `cluster_new_detections(detection_ids, thresholds) -> ClusterReview` | 1) Match each detection against existing labeled cluster centroids (cosine ≥ 0.55). 2) HAC-cluster the unmatched remainder (average-linkage, cosine, stop at ~0.42). Pets clustered separately with a looser threshold. |
| `move_face(detection_id, target_cluster_id)` | Drag-drop target. Recompute source + target centroids. |
| `split_cluster(source_id, face_ids) -> new_cluster_id` | Drag-to-new-cluster. |
| `merge_clusters(source_id, dest_id)` | Drag cluster-onto-cluster. |
| `remove_detection(detection_id)` | "Not a face" — detaches from cluster, keeps row so a rescan doesn't resurrect it. |
| `label_cluster(cluster_id, name, category)` | Creates/links library `FaceEntry` rows sharing one `person_id`; stores `person_id` on the cluster. |
| `get_people_for_photo(photo_path) -> Vec<String>` | O(1) join used by rename preview. |
| `list_clusters_with_samples(limit_per_cluster) -> Vec<ClusterCard>` | Feeds the Review panel. |
| `estimate_scan(photo_paths) -> ScanEstimate` | Returns {low_seconds, high_seconds, cost_usd, needs_calibration}. Uses EWMA from settings, or triggers 10-photo calibration. |
| `sync_push(batch_size)` / `sync_pull(since)` | Background workers for Supabase round-trip. |
| `compute_photo_hash(path) -> String` | xxHash3 of file contents, cached on `PhotoMetadata`. |

HAC implementation is ~100 lines — pairwise cosine matrix, priority queue on
closest pair, stop when min distance ≥ threshold. At 1500 faces the matrix is
1500² × 4 bytes ≈ 9 MB, fine in RAM. For scale beyond that, switch to a
canopy + HAC hybrid later.

### Tuning defaults (start here, refine from real runs)

- Match-to-existing threshold: cosine ≥ **0.55** (tight — avoid false merges to labeled people)
- HAC merge threshold: cosine ≥ **0.42** (looser — OK to over-cluster, user can merge)
- Pet HAC threshold: cosine ≥ **0.30** (pet embeddings are noisy; expect manual work)
- Cross-category merges: **disallowed** (male/female/pet never auto-merge)

## Frontend — Cluster Review Panel

New component: `src/components/FaceClusterReview/ClusterReviewPanel.tsx`,
replacing the inline face-save UI in
[RenamePreview.tsx](src/components/RenamePreview/RenamePreview.tsx) for the
scan phase.

Layout (top to bottom):

1. **Known people** — labeled clusters from prior runs + this run's auto-matched
   - Collapsed card: avatar + name + "47 faces, 3 new this scan"
   - Expand shows all member thumbnails
2. **New clusters** — this run's unlabeled groups
   - 3×3 sample grid, member count, empty label input
   - Inline "Label this cluster" field → `label_cluster`
3. **Orphans** — removed/unmatched singletons
   - Strip of thumbnails with "×" to permanently hide

### Drag-and-drop rules (react-dnd or native HTML5 DnD)

| Drag | Drop target | Effect |
|---|---|---|
| Face thumbnail | Another cluster card | `move_face` |
| Face thumbnail | "+ New cluster" zone | `split_cluster` with that one face |
| Multi-selected faces | New cluster zone | `split_cluster` with selection |
| Cluster card | Another cluster card | `merge_clusters` (confirm if both labeled) |
| Face thumbnail | Trash zone | `remove_detection` |

UI updates optimistically; backend confirms and returns authoritative state.

### Rename integration

`RenamePreview.tsx` already consumes `PhotoMetadata.detected_people`
([photo.rs:39](src-tauri/src/models/photo.rs#L39)). The only change: populate
that field from `get_people_for_photo(path)` instead of from
`recognize_faces`. One call per photo, DB-backed, no ML. The `{people}`
template token works unchanged ([template.rs](src-tauri/src/models/template.rs)).

## Migration from current system

1. First launch after upgrade: migrate existing `FaceEntry` rows with non-null
   `person_id` into the `clusters` table (one cluster per distinct `person_id`,
   centroid = average of member embeddings, label = name).
2. `recognize_faces` stays available for a release as a fallback for photos
   scanned outside the cluster flow.
3. The comment at
   [face_recognition.rs:9](src-tauri/src/services/face_recognition.rs#L9)
   ("face_embedding module no longer used") is inaccurate — embeddings are
   actively used (cosine_similarity, extract_faces at lines 1800, 1831, 1835,
   2203, 2451, 2621, 2640, 2663). Clustering relies on this and will keep it
   load-bearing.

## Risks & open questions

- **Embedding throughput** — InsightFace has a 30 s per-face timeout
  ([face_embedding.rs:67](src-tauri/src/services/face_embedding.rs#L67)).
  500 photos × 2 faces × even 2 s real latency ≈ 33 min worst case. Scan must
  persist progress row-by-row so a mid-scan crash doesn't restart. Current
  concurrency cap of 3–4 is probably too low for large batches; bump after
  measuring.
- **Pet clustering quality** — ArcFace embeddings are trained on humans. Worst
  case: drop auto-clustering for pets and require manual grouping, which is
  still much better than today's one-pet-at-a-time flow.
- **Kids / siblings** — known to over-cluster. Merge/split must feel
  effortless; the drag-drop design is specifically chosen to make this the
  cheapest possible correction.
- **Re-labeling an auto-matched cluster** — if auto-match assigns a face to
  the wrong known person, moving it elsewhere should decay that person's
  centroid. Needs an "undo auto-match" affordance per face.
- **Detection dedupe key** — the UNIQUE constraint on
  `(photo_hash, bbox_x, bbox_y, bbox_w, bbox_h)` makes rescans idempotent.
  Bbox floats come from Gemini and may drift slightly run-to-run; consider
  rounding to 4 decimals before insert.
- **Sync scale** — a user with 50k scanned photos × 2 faces = 100k detection
  rows × 2 KB embedding ≈ 200 MB in Postgres. pgvector ivfflat handles this
  fine, but initial pull on a new device is a sizable download. Strategy:
  pull clusters (small) immediately; pull detections on demand when a photo
  with matching hash appears locally.
- **Key recovery** — client-side AES means losing the password = losing the
  encrypted face data. Needs a recovery flow (escrowed key, or require
  re-labeling on password reset). Decide before launch.
- **Calibration accuracy** — the first-run 10-photo sample may not reflect
  full-batch conditions (network warm-up, rate limits). The ±30% band should
  cover it; live refinement during scan mitigates the rest.

## Rough implementation order

1. SQLite schema + `face_clustering.rs` skeleton, migration from manifest
2. `compute_photo_hash` (xxHash3) wired into `PhotoMetadata`
3. `scan_and_embed_photos` (wraps existing detect + embed paths, persists rows)
4. `estimate_scan` + first-run calibration flow + pre-scan modal
5. HAC + match-to-existing in `cluster_new_detections`
6. `get_people_for_photo` and rewire `RenamePreview` to use it
7. Backend CRUD commands (move / split / merge / remove / label)
8. `ClusterReviewPanel` with static layout + label input
9. Drag-and-drop interactions
10. "Known people" collapsed view + auto-match display
11. Supabase schema migration (Postgres tables, RLS, Storage bucket)
12. Client-side AES-GCM encryption layer for embeddings + crops
13. Sync workers (push dirty, pull since last_sync); offline tolerance
14. Migration of existing face library, retire the old inline face-save UI
