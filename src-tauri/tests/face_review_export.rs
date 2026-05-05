//! Export unlabeled clusters that touch any test_photos/ file as an HTML
//! review page. The user opens the page in a browser, types a name next to
//! each cluster they recognize, and clicks "Download labels.json". The
//! resulting file goes to `test_photos/_review/labels.json`. The
//! `face_review_apply` test reads it and calls `label_cluster` for each
//! entry.
//!
//! Run:
//!   cargo test --test face_review_export -- --nocapture

use photo_rename_lib::services::face_clustering as fc;
use rusqlite::{params, Connection};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

fn find_repo_root() -> Option<PathBuf> {
    let mut dir = std::env::current_dir().ok()?;
    for _ in 0..5 {
        if dir.join("test_photos").is_dir() {
            return Some(dir);
        }
        if !dir.pop() {
            break;
        }
    }
    None
}

fn data_dir() -> PathBuf {
    dirs::data_dir()
        .map(|d| d.join("com.scotlarsen.photo-rename"))
        .expect("data dir")
}

fn file_to_base64(path: &Path) -> Option<String> {
    let mut f = fs::File::open(path).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    // Tiny base64 encoder — avoids adding a crate
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(buf.len() * 4 / 3 + 4);
    for chunk in buf.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[((b0 & 0b11) << 4 | b1 >> 4) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((b1 & 0b1111) << 2 | b2 >> 6) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(b2 & 0b111111) as usize] as char);
        } else {
            out.push('=');
        }
    }
    Some(out)
}

fn filename_of(p: &str) -> String {
    Path::new(p)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| p.to_string())
}

struct ClusterCard {
    cluster_id: String,
    category: String,
    member_count: i64,
    source_photos: Vec<String>, // photo filenames
    thumbnails: Vec<String>,    // base64 data URLs
}

fn collect_cards(conn: &Connection) -> Vec<ClusterCard> {
    // Get unlabeled clusters that contain at least one test_photos detection.
    let mut stmt = conn
        .prepare(
            "SELECT DISTINCT c.id, c.category, c.member_count
             FROM clusters c
             JOIN detections d ON d.cluster_id = c.id
             WHERE c.label IS NULL
               AND d.photo_path LIKE '%test_photos%'
             ORDER BY c.member_count DESC, c.id",
        )
        .unwrap();
    let rows: Vec<(String, String, i64)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .filter_map(|r| r.ok())
        .collect();

    let mut cards: Vec<ClusterCard> = Vec::new();
    for (cluster_id, category, member_count) in rows {
        // Top 4 members (prefer test_photos ones so the user sees the
        // actual faces they're being asked to name).
        let mut mstmt = conn
            .prepare(
                "SELECT crop_path, photo_path FROM detections
                 WHERE cluster_id = ?1
                 ORDER BY CASE WHEN photo_path LIKE '%test_photos%' THEN 0 ELSE 1 END,
                          detected_at
                 LIMIT 4",
            )
            .unwrap();
        let members: Vec<(String, String)> = mstmt
            .query_map(params![cluster_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .filter_map(|r| r.ok())
            .collect();

        let thumbnails: Vec<String> = members
            .iter()
            .filter_map(|(crop, _)| file_to_base64(Path::new(crop)))
            .map(|b64| format!("data:image/jpeg;base64,{}", b64))
            .collect();
        let source_photos: Vec<String> =
            members.iter().map(|(_, p)| filename_of(p)).collect();
        cards.push(ClusterCard {
            cluster_id,
            category,
            member_count,
            source_photos,
            thumbnails,
        });
    }
    cards
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn render_html(cards: &[ClusterCard]) -> String {
    let mut body = String::new();
    body.push_str(r#"<!doctype html><html><head><meta charset="utf-8">
<title>Cluster review</title>
<style>
  body{font-family:system-ui,sans-serif;max-width:1200px;margin:20px auto;padding:0 20px}
  h1{margin:0 0 6px}
  .hint{color:#666;margin:0 0 24px;font-size:14px}
  .bar{position:sticky;top:0;background:#fff;padding:10px 0;border-bottom:1px solid #eee;z-index:10;display:flex;gap:10px;align-items:center}
  button{padding:10px 16px;font-size:14px;cursor:pointer;border:1px solid #333;background:#fff;border-radius:6px}
  button.primary{background:#2563eb;color:#fff;border-color:#2563eb}
  .counter{color:#666;font-size:14px}
  .grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(260px,1fr));gap:16px;margin-top:16px}
  .card{border:1px solid #e5e7eb;border-radius:10px;padding:12px;background:#fff}
  .thumbs{display:flex;gap:4px;margin-bottom:8px;flex-wrap:wrap}
  .thumbs img{width:56px;height:56px;object-fit:cover;border-radius:6px;background:#eee}
  .meta{font-size:12px;color:#666;margin-bottom:8px}
  .meta .cat{display:inline-block;padding:1px 6px;background:#f3f4f6;border-radius:4px;margin-right:4px}
  input[type=text]{width:100%;box-sizing:border-box;padding:6px 8px;border:1px solid #d1d5db;border-radius:6px;font-size:14px}
  input.filled{border-color:#10b981;background:#f0fdf4}
  .src{font-size:11px;color:#9ca3af;margin-top:6px;max-height:32px;overflow:hidden}
</style>
</head><body>"#);
    body.push_str(&format!(
        "<h1>Cluster review ({} unlabeled clusters touching test_photos)</h1>",
        cards.len()
    ));
    body.push_str(
        r#"<p class="hint">Type a name on any cluster you recognize.
         Blank = skip (will stay unlabeled). Same name across multiple clusters is fine —
         they'll share a person_id. Click <b>Download labels.json</b> and save to
         <code>test_photos/_review/labels.json</code>, then run the face_review_apply test.</p>"#,
    );
    body.push_str(r#"<div class="bar">
<button class="primary" onclick="download()">Download labels.json</button>
<span class="counter" id="counter">0 filled</span>
<span class="counter">Progress auto-saves to browser localStorage.</span>
</div>"#);
    body.push_str(r#"<div class="grid">"#);
    for c in cards {
        let thumbs: String = c
            .thumbnails
            .iter()
            .map(|t| format!(r#"<img src="{}">"#, t))
            .collect();
        let srcs: String = c
            .source_photos
            .iter()
            .take(2)
            .map(|s| escape_html(s))
            .collect::<Vec<_>>()
            .join(", ");
        let more = if c.source_photos.len() > 2 {
            format!(" (+{} more)", c.source_photos.len() - 2)
        } else {
            String::new()
        };
        body.push_str(&format!(
            r#"<div class="card">
<div class="thumbs">{}</div>
<div class="meta"><span class="cat">{}</span><span>{} member{}</span></div>
<input type="text" data-cid="{}" placeholder="name (blank = skip)" oninput="onInput(this)">
<div class="src">from: {}{}</div>
<div class="meta" style="margin-top:6px;font-family:monospace;color:#bbb">{}</div>
</div>"#,
            thumbs,
            escape_html(&c.category),
            c.member_count,
            if c.member_count == 1 { "" } else { "s" },
            escape_html(&c.cluster_id),
            srcs,
            more,
            &c.cluster_id[..8]
        ));
    }
    body.push_str("</div>");
    body.push_str(r#"<script>
const STORAGE_KEY='cluster_review_labels_v1';
function load(){
  const s = localStorage.getItem(STORAGE_KEY);
  if(!s) return;
  try{
    const obj = JSON.parse(s);
    document.querySelectorAll('input[data-cid]').forEach(inp=>{
      const v = obj[inp.dataset.cid];
      if(v){inp.value = v; inp.classList.add('filled');}
    });
  }catch(e){}
  updateCounter();
}
function persist(){
  const obj = {};
  document.querySelectorAll('input[data-cid]').forEach(inp=>{
    const v = inp.value.trim();
    if(v) obj[inp.dataset.cid] = v;
  });
  localStorage.setItem(STORAGE_KEY, JSON.stringify(obj));
}
function onInput(inp){
  inp.classList.toggle('filled', inp.value.trim().length > 0);
  persist();
  updateCounter();
}
function updateCounter(){
  const n = Array.from(document.querySelectorAll('input[data-cid]')).filter(i=>i.value.trim()).length;
  document.getElementById('counter').textContent = n + ' filled';
}
function download(){
  const obj = {};
  document.querySelectorAll('input[data-cid]').forEach(inp=>{
    const v = inp.value.trim();
    if(v) obj[inp.dataset.cid] = v;
  });
  const blob = new Blob([JSON.stringify(obj, null, 2)], {type:'application/json'});
  const a = document.createElement('a');
  a.href = URL.createObjectURL(blob);
  a.download = 'labels.json';
  a.click();
}
load();
</script></body></html>"#);
    body
}

#[test]
fn export_unlabeled_test_photo_clusters_as_review_html() {
    let repo = match find_repo_root() {
        Some(r) => r,
        None => {
            eprintln!("SKIP: no repo root");
            return;
        }
    };
    let data_dir_str = data_dir().to_string_lossy().to_string();
    let conn = match fc::open_db(&data_dir_str) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("SKIP: open_db: {}", e);
            return;
        }
    };

    let cards = collect_cards(&conn);
    let review_dir = repo.join("test_photos").join("_review");
    fs::create_dir_all(&review_dir).unwrap();

    let html = render_html(&cards);
    let out = review_dir.join("review.html");
    fs::write(&out, &html).unwrap();

    // Also write an empty labels.json shell so the user knows the expected location.
    let labels_path = review_dir.join("labels.json");
    if !labels_path.exists() {
        fs::write(&labels_path, "{}\n").unwrap();
    }

    eprintln!("Wrote {} cluster cards to {}", cards.len(), out.display());
    eprintln!("Open that file in a browser, fill in names, click 'Download labels.json',");
    eprintln!("save to {}, then run:", labels_path.display());
    eprintln!("  cargo test --test face_review_apply -- --nocapture");
}
