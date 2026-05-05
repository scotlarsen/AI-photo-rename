//! E2E test for remove_cluster: create detections, cluster them, then remove
//! a cluster and verify all state is consistent. Tests the exact same code
//! path the Tauri command uses.

use photo_rename_lib::services::face_clustering::{
    self, ClusterThresholds, FaceDetection,
};
use chrono::Utc;

fn make_det(id: &str, photo_hash: &str, emb: Vec<f32>, category: &str) -> FaceDetection {
    FaceDetection {
        id: id.into(),
        photo_hash: photo_hash.into(),
        photo_path: format!("/photos/{}.jpg", photo_hash),
        bbox: [0.1 + (id.len() as f64) * 0.01, 0.2, 0.3, 0.4],
        crop_path: format!("/crops/{}.jpg", id),
        embedding: Some(emb),
        category: category.into(),
        cluster_id: None,
        detected_at: Utc::now().to_rfc3339(),
        synced_at: None,
        data_url: None,
    }
}

fn unit(v: Vec<f32>) -> Vec<f32> {
    let norm: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    v.iter().map(|x| x / norm).collect()
}

#[test]
fn remove_cluster_full_round_trip() {
    let tmp = tempfile::TempDir::new().unwrap();
    let data_dir = tmp.path().to_str().unwrap();

    // 1. Open DB
    let mut conn = face_clustering::open_db(data_dir).expect("open_db");

    // 2. Insert 3 detections
    let emb = unit(vec![1.0, 0.1, 0.0, 0.0]);
    let d1 = make_det("d1", "h1", emb.clone(), "male");
    let d2 = make_det("d2", "h2", emb.clone(), "male");
    let d3 = make_det("d3", "h3", emb.clone(), "male");

    face_clustering::insert_detection(&conn, &d1).expect("insert d1");
    face_clustering::insert_detection(&conn, &d2).expect("insert d2");
    face_clustering::insert_detection(&conn, &d3).expect("insert d3");

    // 3. Cluster them
    let ids: Vec<String> = vec!["d1".into(), "d2".into(), "d3".into()];
    let review = face_clustering::cluster_detections_by_ids(
        &mut conn,
        &ids,
        &ClusterThresholds::default(),
    )
    .expect("cluster");

    assert_eq!(review.new_clusters.len(), 1, "all same embedding → 1 cluster");
    let cluster_id = review.new_clusters[0].cluster_id.clone();

    // 4. Verify cluster exists with 3 members
    let mc: i64 = conn
        .query_row(
            "SELECT member_count FROM clusters WHERE id = ?1",
            rusqlite::params![cluster_id],
            |r| r.get(0),
        )
        .expect("query member_count");
    assert_eq!(mc, 3);

    // 5. Remove the cluster — THE OPERATION UNDER TEST
    let detached = face_clustering::remove_cluster_in_db(&mut conn, &cluster_id)
        .expect("remove_cluster_in_db");
    assert_eq!(detached, 3, "should detach 3 detections");

    // 6. Verify cluster row is gone
    let exists: Option<String> = conn
        .query_row(
            "SELECT id FROM clusters WHERE id = ?1",
            rusqlite::params![cluster_id],
            |r| r.get(0),
        )
        .optional()
        .expect("query cluster");
    assert!(exists.is_none(), "cluster row should be deleted");

    // 7. Verify detections still exist but with cluster_id = NULL
    for det_id in &["d1", "d2", "d3"] {
        let cid: Option<String> = conn
            .query_row(
                "SELECT cluster_id FROM detections WHERE id = ?1",
                rusqlite::params![det_id],
                |r| r.get(0),
            )
            .expect("query detection");
        assert!(cid.is_none(), "detection {} should have cluster_id=NULL", det_id);
    }

    // 8. Calling remove again on the same cluster should fail gracefully
    let err = face_clustering::remove_cluster_in_db(&mut conn, &cluster_id);
    assert!(err.is_err(), "removing a non-existent cluster should error");
    assert!(
        err.unwrap_err().contains("not found"),
        "error message should say 'not found'"
    );
}

use rusqlite::OptionalExtension;
