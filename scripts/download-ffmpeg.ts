/**
 * Download FFmpeg for the current platform and place it in the sidecar directory.
 *
 * Usage: npx tsx scripts/download-ffmpeg.ts
 *
 * FFmpeg is used to decode HEIC/HEVC still images that carry NO embedded JPEG
 * preview (common for Android photos). exiftool can pull an embedded preview
 * when one exists, but it can't transcode the HEVC image data — ffmpeg can.
 *
 * On Windows: downloads a static build from gyan.dev (includes the HEVC
 * decoder + HEIF demuxer) and installs ffmpeg.exe as the Tauri sidecar.
 * On macOS/Linux: prints instructions for the system package manager.
 *
 * Mirrors scripts/download-exiftool.ts — the binary lands in
 * src-tauri/binaries/ (gitignored) and CI runs this before the Tauri build.
 */

import { execSync } from "child_process";
import {
  existsSync,
  mkdirSync,
  renameSync,
  rmSync,
  unlinkSync,
  readdirSync,
  statSync,
  createWriteStream,
} from "fs";
import { join, dirname } from "path";
import { fileURLToPath } from "url";

const __filename = fileURLToPath(import.meta.url);
const __dirname = dirname(__filename);

const BINARIES_DIR = join(__dirname, "..", "src-tauri", "binaries");
// Always-latest essentials build. Includes the native HEVC decoder and the
// HEIF demuxer needed to decode preview-less HEIC stills.
const FFMPEG_WIN_URL =
  "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";

async function downloadFile(url: string, dest: string) {
  console.log(`Downloading ${url}...`);
  const response = await fetch(url, { redirect: "follow" });
  if (!response.ok) throw new Error(`Failed to download: ${response.statusText}`);
  const fileStream = createWriteStream(dest);
  const reader = response.body?.getReader();
  if (!reader) throw new Error("No response body");

  let downloaded = 0;
  while (true) {
    const { done, value } = await reader.read();
    if (done) break;
    fileStream.write(Buffer.from(value));
    downloaded += value.length;
    process.stdout.write(`\rDownloaded ${(downloaded / 1024 / 1024).toFixed(1)} MB`);
  }
  fileStream.end();
  await new Promise((resolve) => fileStream.on("finish", resolve));
  console.log("");
}

/** Recursively find the first `ffmpeg.exe` under a directory. */
function findFfmpegExe(dir: string): string | null {
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    const st = statSync(full);
    if (st.isDirectory()) {
      const found = findFfmpegExe(full);
      if (found) return found;
    } else if (entry.toLowerCase() === "ffmpeg.exe") {
      return full;
    }
  }
  return null;
}

async function main() {
  mkdirSync(BINARIES_DIR, { recursive: true });

  const platform = process.platform;
  const arch = process.arch;

  if (platform === "win32") {
    const targetExe = join(BINARIES_DIR, "ffmpeg-x86_64-pc-windows-msvc.exe");

    if (existsSync(targetExe)) {
      console.log(`FFmpeg already exists at ${targetExe}`);
      return;
    }

    const zipPath = join(BINARIES_DIR, "ffmpeg.zip");
    const extractDir = join(BINARIES_DIR, "ffmpeg_extract");

    await downloadFile(FFMPEG_WIN_URL, zipPath);

    console.log("Extracting...");
    rmSync(extractDir, { recursive: true, force: true });
    execSync(
      `powershell -Command "Expand-Archive -Force '${zipPath}' '${extractDir}'"`,
      { stdio: "pipe" }
    );

    const exe = findFfmpegExe(extractDir);
    if (exe) {
      renameSync(exe, targetExe);
      console.log(`Installed: ${targetExe}`);
    } else {
      console.error("Could not find ffmpeg.exe in the extracted archive.");
      console.log(`Please place an ffmpeg.exe at:\n  ${targetExe}`);
    }

    // Clean up
    try { unlinkSync(zipPath); } catch { /* ignore */ }
    try { rmSync(extractDir, { recursive: true, force: true }); } catch { /* ignore */ }
  } else {
    console.log("For macOS: brew install ffmpeg");
    console.log("For Linux: sudo apt install ffmpeg");
    console.log("");
    console.log("Or download a static build and place the binary at:");
    if (platform === "darwin") {
      if (arch === "arm64") {
        console.log(`  ${join(BINARIES_DIR, "ffmpeg-aarch64-apple-darwin")}`);
      } else {
        console.log(`  ${join(BINARIES_DIR, "ffmpeg-x86_64-apple-darwin")}`);
      }
    } else {
      console.log(`  ${join(BINARIES_DIR, "ffmpeg-x86_64-unknown-linux-gnu")}`);
    }
  }
}

main().catch(console.error);
