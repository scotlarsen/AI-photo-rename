/**
 * Build the GeoNames SQLite database for offline reverse geocoding.
 *
 * Downloads the cities500.zip from GeoNames (all cities with population > 500),
 * parses the TSV file, and creates a SQLite database with an R-tree spatial index.
 *
 * Usage: npx tsx scripts/build-geonames-db.ts
 * Output: src-tauri/resources/geonames.db (~20MB)
 *
 * Requires: better-sqlite3, tsx
 */

import { execSync } from "child_process";
import { createReadStream, existsSync, mkdirSync, unlinkSync, createWriteStream } from "fs";
import { createInterface } from "readline";
import { pipeline } from "stream/promises";
import { join, dirname } from "path";
import { fileURLToPath } from "url";

const __filename = fileURLToPath(import.meta.url);
const __dirname = dirname(__filename);

const GEONAMES_URL = "https://download.geonames.org/export/dump/cities500.zip";
const COUNTRY_INFO_URL = "https://download.geonames.org/export/dump/countryInfo.txt";
const OUTPUT_DIR = join(__dirname, "..", "src-tauri", "resources");
const TEMP_DIR = join(__dirname, "..", "temp");
const DB_PATH = join(OUTPUT_DIR, "geonames.db");

// Country code -> country name mapping
const countryNames: Map<string, string> = new Map();

async function downloadFile(url: string, dest: string) {
  console.log(`Downloading ${url}...`);
  const response = await fetch(url);
  if (!response.ok) throw new Error(`Failed to download: ${response.statusText}`);
  const fileStream = createWriteStream(dest);
  const reader = response.body?.getReader();
  if (!reader) throw new Error("No response body");

  while (true) {
    const { done, value } = await reader.read();
    if (done) break;
    fileStream.write(Buffer.from(value));
  }
  fileStream.end();
  await new Promise((resolve) => fileStream.on("finish", resolve));
}

async function loadCountryNames() {
  const tempFile = join(TEMP_DIR, "countryInfo.txt");
  await downloadFile(COUNTRY_INFO_URL, tempFile);

  const rl = createInterface({ input: createReadStream(tempFile) });
  for await (const line of rl) {
    if (line.startsWith("#")) continue;
    const parts = line.split("\t");
    if (parts.length >= 5) {
      countryNames.set(parts[0], parts[4]); // ISO code -> country name
    }
  }
  console.log(`Loaded ${countryNames.size} country names`);
}

async function main() {
  // Create directories
  mkdirSync(OUTPUT_DIR, { recursive: true });
  mkdirSync(TEMP_DIR, { recursive: true });

  // Download and extract
  const zipPath = join(TEMP_DIR, "cities500.zip");
  if (!existsSync(zipPath)) {
    await downloadFile(GEONAMES_URL, zipPath);
  }

  console.log("Extracting...");
  // Use PowerShell to extract on Windows
  execSync(
    `powershell -Command "Expand-Archive -Force '${zipPath}' '${TEMP_DIR}'"`,
    { stdio: "pipe" }
  );

  // Load country names
  await loadCountryNames();

  // Create SQLite database
  console.log("Creating SQLite database...");

  // We'll use a simple approach: generate SQL and pipe it
  // For production, use better-sqlite3
  const Database = (await import("better-sqlite3")).default;

  if (existsSync(DB_PATH)) unlinkSync(DB_PATH);
  const db = new Database(DB_PATH);

  db.exec(`
    CREATE TABLE geonames (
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

    CREATE VIRTUAL TABLE geonames_rtree USING rtree(
      id,
      min_lat, max_lat,
      min_lon, max_lon
    );

    CREATE INDEX idx_geonames_country ON geonames(country_code);
  `);

  // Parse cities500.txt (tab-separated)
  const tsvPath = join(TEMP_DIR, "cities500.txt");
  const rl = createInterface({ input: createReadStream(tsvPath) });

  const insertGeo = db.prepare(
    `INSERT INTO geonames (id, name, ascii_name, latitude, longitude, country_code, country, region, population)
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)`
  );
  const insertRtree = db.prepare(
    `INSERT INTO geonames_rtree (id, min_lat, max_lat, min_lon, max_lon)
     VALUES (?, ?, ?, ?, ?)`
  );

  const insertBatch = db.transaction((rows: any[][]) => {
    for (const row of rows) {
      insertGeo.run(...row);
      // R-tree: point as tiny box
      insertRtree.run(row[0], row[3], row[3], row[4], row[4]);
    }
  });

  let count = 0;
  let batch: any[][] = [];

  for await (const line of rl) {
    const parts = line.split("\t");
    if (parts.length < 15) continue;

    const geonameid = parseInt(parts[0]);
    const name = parts[1];
    const asciiName = parts[2];
    const lat = parseFloat(parts[4]);
    const lon = parseFloat(parts[5]);
    const countryCode = parts[8];
    const admin1 = parts[10]; // Region/state code
    const population = parseInt(parts[14]) || 0;

    const country = countryNames.get(countryCode) || countryCode;

    batch.push([geonameid, name, asciiName, lat, lon, countryCode, country, admin1 || null, population]);

    if (batch.length >= 5000) {
      insertBatch(batch);
      count += batch.length;
      batch = [];
      process.stdout.write(`\rInserted ${count} cities...`);
    }
  }

  if (batch.length > 0) {
    insertBatch(batch);
    count += batch.length;
  }

  db.close();

  console.log(`\nDone! Created ${DB_PATH} with ${count} cities.`);

  // Cleanup temp files
  try {
    unlinkSync(zipPath);
    unlinkSync(tsvPath);
    unlinkSync(join(TEMP_DIR, "countryInfo.txt"));
  } catch { /* ignore cleanup errors */ }
}

main().catch(console.error);
