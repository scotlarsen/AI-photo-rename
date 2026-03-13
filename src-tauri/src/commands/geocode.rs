use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeoLocation {
    pub city: String,
    pub region: Option<String>,
    pub country: String,
    pub country_code: String,
    pub distance_km: f64,
}

/// Lazy-initialized database connection
static DB_CONNECTION: Mutex<Option<Connection>> = Mutex::new(None);

/// Initialize the GeoNames database from the bundled resource
fn get_connection(db_path: &str) -> Result<(), String> {
    let mut conn = DB_CONNECTION.lock().map_err(|e| e.to_string())?;
    if conn.is_none() {
        let c = Connection::open(db_path)
            .map_err(|e| format!("Failed to open GeoNames DB: {}", e))?;
        *conn = Some(c);
    }
    Ok(())
}

/// Reverse geocode GPS coordinates to a location name.
/// Uses an R-tree spatial index for fast nearest-neighbor lookup.
/// If db_path is empty, looks for the bundled geonames.db next to the executable.
#[tauri::command]
pub async fn reverse_geocode(
    latitude: f64,
    longitude: f64,
    db_path: String,
) -> Result<GeoLocation, String> {
    let resolved_path = if db_path.is_empty() {
        // Look for bundled resource next to executable
        let exe_dir = std::env::current_exe()
            .map_err(|e| e.to_string())?
            .parent()
            .ok_or("Cannot get exe directory")?
            .to_path_buf();

        // In dev mode: exe at src-tauri/target/debug/, resources at src-tauri/resources/
        let candidates = vec![
            exe_dir.join("resources/geonames.db"),           // production (bundled)
            exe_dir.join("../../resources/geonames.db"),     // dev: target/debug -> src-tauri/resources
            exe_dir.join("../resources/geonames.db"),        // dev alt
            exe_dir.join("../../../resources/geonames.db"),  // dev alt
        ];

        candidates
            .into_iter()
            .find(|p| p.exists())
            .map(|p| p.to_string_lossy().to_string())
            .ok_or("GeoNames database not found. Run: npx tsx scripts/build-geonames-db.ts")?
    } else {
        db_path
    };

    get_connection(&resolved_path)?;

    let conn = DB_CONNECTION.lock().map_err(|e| e.to_string())?;
    let conn = conn
        .as_ref()
        .ok_or("Database not initialized")?;

    // Query using R-tree spatial index for nearest city
    // Search within a ~50km bounding box first, then find closest
    let delta = 0.5; // ~50km at equator

    let result = conn.query_row(
        "SELECT g.name, g.region, g.country, g.country_code, g.latitude, g.longitude
         FROM geonames g
         INNER JOIN geonames_rtree r ON g.id = r.id
         WHERE r.min_lat <= ?1 + ?3 AND r.max_lat >= ?1 - ?3
           AND r.min_lon <= ?2 + ?3 AND r.max_lon >= ?2 - ?3
         ORDER BY (g.latitude - ?1) * (g.latitude - ?1) + (g.longitude - ?2) * (g.longitude - ?2)
         LIMIT 1",
        rusqlite::params![latitude, longitude, delta],
        |row| {
            let city: String = row.get(0)?;
            let region: Option<String> = row.get(1)?;
            let country: String = row.get(2)?;
            let country_code: String = row.get(3)?;
            let lat: f64 = row.get(4)?;
            let lon: f64 = row.get(5)?;

            let distance = haversine_distance(latitude, longitude, lat, lon);

            Ok(GeoLocation {
                city,
                region,
                country,
                country_code,
                distance_km: distance,
            })
        },
    );

    match result {
        Ok(location) => Ok(location),
        Err(rusqlite::Error::QueryReturnedNoRows) => {
            // Widen search radius and try again
            let wide_delta = 2.0; // ~200km
            conn.query_row(
                "SELECT g.name, g.region, g.country, g.country_code, g.latitude, g.longitude
                 FROM geonames g
                 INNER JOIN geonames_rtree r ON g.id = r.id
                 WHERE r.min_lat <= ?1 + ?3 AND r.max_lat >= ?1 - ?3
                   AND r.min_lon <= ?2 + ?3 AND r.max_lon >= ?2 - ?3
                 ORDER BY (g.latitude - ?1) * (g.latitude - ?1) + (g.longitude - ?2) * (g.longitude - ?2)
                 LIMIT 1",
                rusqlite::params![latitude, longitude, wide_delta],
                |row| {
                    let city: String = row.get(0)?;
                    let region: Option<String> = row.get(1)?;
                    let country: String = row.get(2)?;
                    let country_code: String = row.get(3)?;
                    let lat: f64 = row.get(4)?;
                    let lon: f64 = row.get(5)?;

                    let distance = haversine_distance(latitude, longitude, lat, lon);

                    Ok(GeoLocation {
                        city,
                        region,
                        country,
                        country_code,
                        distance_km: distance,
                    })
                },
            )
            .map_err(|e| format!("No location found near ({}, {}): {}", latitude, longitude, e))
        }
        Err(e) => Err(format!("Geocoding query failed: {}", e)),
    }
}

/// Haversine formula to calculate distance between two GPS coordinates in km
fn haversine_distance(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let r = 6371.0; // Earth's radius in km
    let dlat = (lat2 - lat1).to_radians();
    let dlon = (lon2 - lon1).to_radians();
    let a = (dlat / 2.0).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (dlon / 2.0).sin().powi(2);
    let c = 2.0 * a.sqrt().asin();
    r * c
}
