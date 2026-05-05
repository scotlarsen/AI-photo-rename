-- One-shot cleanup for an inflated clusters.db.
--
-- Fixes two conditions that accumulated before the member_count / ghost-
-- cluster bookkeeping fixes landed:
--
--   1. Clusters whose member_count does not reflect actual detection rows.
--   2. Unlabeled "ghost" clusters with zero linked detections (abandoned
--      from prior HAC re-runs).
--   3. Same-label clusters with disjoint person_ids (e.g. Sophie|male +
--      Sophie|female). Unifying person_id lets downstream merge/search
--      treat them as one person.
--
-- Run BEFORE re-running the accuracy test:
--   sqlite3 "%APPDATA%/com.scotlarsen.photo-rename/face_library/clusters.db" < scripts/cleanup_clusters_db.sql
--
-- Labeled-but-empty clusters (manifest seeds) are left in place — their
-- centroid is still a useful match target and the user may expect the
-- label to remain visible.

BEGIN;

-- 1. Refresh every cluster's member_count from actual detection rows.
UPDATE clusters
   SET member_count = (
         SELECT COUNT(*) FROM detections d WHERE d.cluster_id = clusters.id
       );

-- 2. Delete unlabeled clusters that now have zero detections.
DELETE FROM clusters
 WHERE label IS NULL AND member_count = 0;

-- 3. Unify person_id across clusters that share a label
--    (case-insensitive, trim). Pick the earliest-created cluster's
--    person_id as the canonical one.
WITH canonical AS (
  SELECT LOWER(TRIM(label)) AS key,
         (SELECT person_id FROM clusters c2
           WHERE LOWER(TRIM(c2.label)) = LOWER(TRIM(c1.label))
             AND c2.person_id IS NOT NULL
           ORDER BY c2.created_at ASC, c2.id ASC
           LIMIT 1) AS canonical_pid
    FROM clusters c1
   WHERE c1.label IS NOT NULL
   GROUP BY LOWER(TRIM(c1.label))
)
UPDATE clusters
   SET person_id = (SELECT canonical_pid FROM canonical
                     WHERE canonical.key = LOWER(TRIM(clusters.label))),
       synced_at = NULL
 WHERE label IS NOT NULL
   AND person_id IS NOT NULL
   AND person_id != (SELECT canonical_pid FROM canonical
                      WHERE canonical.key = LOWER(TRIM(clusters.label)));

COMMIT;

-- Summary after cleanup
SELECT 'clusters_total'              AS metric, COUNT(*) AS value FROM clusters
UNION ALL
SELECT 'clusters_labeled'            AS metric, COUNT(*) FROM clusters WHERE label IS NOT NULL
UNION ALL
SELECT 'clusters_unlabeled'          AS metric, COUNT(*) FROM clusters WHERE label IS NULL
UNION ALL
SELECT 'detections_total'            AS metric, COUNT(*) FROM detections
UNION ALL
SELECT 'detections_with_cluster'     AS metric, COUNT(*) FROM detections WHERE cluster_id IS NOT NULL
UNION ALL
SELECT 'detections_orphan'           AS metric, COUNT(*) FROM detections WHERE cluster_id IS NULL
UNION ALL
SELECT 'same_label_person_id_groups' AS metric, COUNT(*) FROM
  (SELECT LOWER(TRIM(label)) FROM clusters WHERE label IS NOT NULL
   GROUP BY LOWER(TRIM(label)) HAVING COUNT(DISTINCT person_id) > 1);
