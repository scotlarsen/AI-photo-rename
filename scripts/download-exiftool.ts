/**
 * Download ExifTool for the current platform and place it in the sidecar directory.
 *
 * Usage: npx tsx scripts/download-exiftool.ts
 *
 * On Windows: Downloads the Windows executable from SourceForge
 * On macOS/Linux: Prints instructions for system package manager
 */

import { execSync } from "child_process";
import { existsSync, mkdirSync, renameSync, unlinkSync, readdirSync, createWriteStream } from "fs";
import { join, dirname } from "path";
import { fileURLToPath } from "url";

const __filename = fileURLToPath(import.meta.url);
const __dirname = dirname(__filename);

const EXIFTOOL_VERSION = "13.52";
const BINARIES_DIR = join(__dirname, "..", "src-tauri", "binaries");

async function downloadFile(url: string, dest: string) {
  console.log(`Downloading ${url}...`);
  // Follow redirects (SourceForge uses them)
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

async function main() {
  mkdirSync(BINARIES_DIR, { recursive: true });

  const platform = process.platform;
  const arch = process.arch;

  if (platform === "win32") {
    const targetExe = join(BINARIES_DIR, "exiftool-x86_64-pc-windows-msvc.exe");

    if (existsSync(targetExe)) {
      console.log(`ExifTool already exists at ${targetExe}`);
      return;
    }

    // Download 64-bit Windows standalone executable from SourceForge
    const url = `https://sourceforge.net/projects/exiftool/files/exiftool-${EXIFTOOL_VERSION}_64.zip/download`;
    const zipPath = join(BINARIES_DIR, "exiftool.zip");

    await downloadFile(url, zipPath);

    console.log("Extracting...");
    execSync(
      `powershell -Command "Expand-Archive -Force '${zipPath}' '${BINARIES_DIR}'"`,
      { stdio: "pipe" }
    );

    // Find the extracted exe - name varies between versions
    const extractedExe = join(BINARIES_DIR, "exiftool(-k).exe");
    const altExe = join(BINARIES_DIR, "exiftool.exe");

    if (existsSync(extractedExe)) {
      renameSync(extractedExe, targetExe);
      console.log(`Installed: ${targetExe}`);
    } else if (existsSync(altExe)) {
      renameSync(altExe, targetExe);
      console.log(`Installed: ${targetExe}`);
    } else {
      // List what was extracted so user can find it
      const files = readdirSync(BINARIES_DIR);
      console.log("Extracted files:", files);
      const exeFile = files.find(f => f.endsWith(".exe") && f.includes("exiftool"));
      if (exeFile) {
        renameSync(join(BINARIES_DIR, exeFile), targetExe);
        console.log(`Installed: ${targetExe}`);
      } else {
        console.error("Could not find exiftool executable in extracted files.");
        console.log("Please manually rename the extracted exe to:");
        console.log(`  ${targetExe}`);
      }
    }

    // Clean up zip
    try { unlinkSync(zipPath); } catch { /* ignore */ }
  } else {
    // macOS / Linux: use system package manager
    console.log("For macOS: brew install exiftool");
    console.log("For Linux: sudo apt install libimage-exiftool-perl");
    console.log("");
    console.log("Or download from https://exiftool.org and place the binary at:");

    if (platform === "darwin") {
      if (arch === "arm64") {
        console.log(`  ${join(BINARIES_DIR, "exiftool-aarch64-apple-darwin")}`);
      } else {
        console.log(`  ${join(BINARIES_DIR, "exiftool-x86_64-apple-darwin")}`);
      }
    } else {
      console.log(`  ${join(BINARIES_DIR, "exiftool-x86_64-unknown-linux-gnu")}`);
    }
  }
}

main().catch(console.error);
