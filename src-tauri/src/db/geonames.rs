/// GeoNames database schema creation.
/// The actual database is pre-built by scripts/build-geonames-db.ts
/// and bundled in src-tauri/resources/geonames.db
///
/// Schema:
/// ```sql
/// CREATE TABLE geonames (
///     id INTEGER PRIMARY KEY,
///     name TEXT NOT NULL,
///     ascii_name TEXT,
///     latitude REAL NOT NULL,
///     longitude REAL NOT NULL,
///     country_code TEXT NOT NULL,
///     country TEXT NOT NULL,
///     region TEXT,
///     population INTEGER DEFAULT 0
/// );
///
/// CREATE VIRTUAL TABLE geonames_rtree USING rtree(
///     id,
///     min_lat, max_lat,
///     min_lon, max_lon
/// );
/// ```
///
/// The R-tree index enables O(log n) spatial queries for nearest-neighbor
/// reverse geocoding. The cities500 dataset includes all cities with
/// population > 500, which provides city-level accuracy globally.

#[allow(dead_code)]
pub const GEONAMES_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS geonames (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    ascii_name TEXT,
    latitude REAL NOT NULL,
    longitude REAL NOT NULL,
    country_code TEXT NOT NULL,
    country TEXT NOT NULL,
    region TEXT,
    population INTEGER DEFAULT 0
);

CREATE VIRTUAL TABLE IF NOT EXISTS geonames_rtree USING rtree(
    id,
    min_lat, max_lat,
    min_lon, max_lon
);

CREATE INDEX IF NOT EXISTS idx_geonames_country ON geonames(country_code);
";
