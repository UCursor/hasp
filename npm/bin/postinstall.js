#!/usr/bin/env node
"use strict";

const crypto = require("crypto");
const fs = require("fs");
const https = require("https");
const path = require("path");
const { execFileSync } = require("child_process");

const pkg = require("../package.json");
const REPO = "UCursor/hasp";
const VERSION = process.env.HASP_VERSION || `v${pkg.version}`;
const SKIP_VERIFY = process.env.HASP_SKIP_VERIFY === "1";

function assetName() {
  const osMap = { win32: "windows", linux: "linux", darwin: "macos" };
  const archMap = { x64: "x86_64", arm64: "arm64" };
  const os = osMap[process.platform];
  const arch = archMap[process.arch];
  if (!os || !arch) {
    throw new Error(`Unsupported platform: ${process.platform}-${process.arch}`);
  }
  const ext = os === "windows" ? "zip" : "tar.gz";
  return `hasp-${os}-${arch}.${ext}`;
}

function download(url, dest, redirects = 0) {
  if (redirects > 5) return Promise.reject(new Error("Too many redirects"));
  if (!url.startsWith("https://")) {
    return Promise.reject(new Error(`Refusing non-HTTPS download URL: ${url}`));
  }
  return new Promise((resolve, reject) => {
    https
      .get(url, { headers: { "User-Agent": "hasp-desktop-npm" } }, (res) => {
        if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) {
          res.resume();
          return resolve(download(res.headers.location, dest, redirects + 1));
        }
        if (res.statusCode !== 200) {
          res.resume();
          return reject(new Error(`HTTP ${res.statusCode} fetching ${url}`));
        }
        const out = fs.createWriteStream(dest);
        res.pipe(out);
        out.on("finish", () => out.close(() => resolve(dest)));
        out.on("error", reject);
      })
      .on("error", reject);
  });
}

function sha256(file) {
  const h = crypto.createHash("sha256");
  h.update(fs.readFileSync(file));
  return h.digest("hex");
}

function parseChecksumForAsset(sumsText, asset) {
  const lines = sumsText.split(/\r?\n/);
  for (const line of lines) {
    const m = /^\s*([0-9a-fA-F]{64})\s+\*?(.+?)\s*$/.exec(line);
    if (m && m[2] === asset) {
      return m[1].toLowerCase();
    }
  }
  return null;
}

function validateTarEntries(archive) {
  const list = execFileSync("tar", ["-tzf", archive], { encoding: "utf8" });
  for (const raw of list.split(/\r?\n/)) {
    const entry = raw.trim();
    if (!entry) continue;
    if (
      entry.startsWith("/") ||
      entry === ".." ||
      entry.startsWith("../") ||
      entry.includes("/../") ||
      entry.endsWith("/..")
    ) {
      throw new Error(`Unsafe tar entry path: ${entry}`);
    }
  }
}

async function main() {
  const asset = assetName();
  const base = `https://github.com/${REPO}/releases/download/${VERSION}`;
  const vendor = path.join(__dirname, "..", "vendor");
  fs.mkdirSync(vendor, { recursive: true });
  const archive = path.join(vendor, asset);
  const sumsPath = path.join(vendor, "SHA256SUMS.txt");

  try {
    console.log(`Downloading ${asset} (${VERSION})...`);
    await download(`${base}/${asset}`, archive);

    if (!SKIP_VERIFY) {
      await download(`${base}/SHA256SUMS.txt`, sumsPath);
      const expected = parseChecksumForAsset(fs.readFileSync(sumsPath, "utf8"), asset);
      if (!expected) {
        throw new Error(`SHA256SUMS.txt does not contain an entry for ${asset}`);
      }
      const actual = sha256(archive);
      if (actual !== expected) {
        throw new Error(`SHA-256 mismatch for ${asset}: expected ${expected}, got ${actual}`);
      }
      console.log("SHA-256 verified.");
    }

    if (asset.endsWith(".zip")) {
      const psScript = [
        "$ErrorActionPreference = 'Stop'",
        "Add-Type -AssemblyName System.IO.Compression.FileSystem",
        "$root = [System.IO.Path]::GetFullPath($env:HASP_DST)",
        "if (-not $root.EndsWith([System.IO.Path]::DirectorySeparatorChar)) { $root += [System.IO.Path]::DirectorySeparatorChar }",
        "$z = [System.IO.Compression.ZipFile]::OpenRead($env:HASP_ZIP)",
        "try {",
        "  foreach ($e in $z.Entries) {",
        "    if ($e.FullName -match '(^|[\\\\/])\\.\\.([\\\\/]|$)' -or [System.IO.Path]::IsPathRooted($e.FullName)) { throw ('Unsafe zip entry: ' + $e.FullName) }",
        "    $dst = [System.IO.Path]::GetFullPath((Join-Path $env:HASP_DST $e.FullName))",
        "    if (-not $dst.StartsWith($root, [System.StringComparison]::OrdinalIgnoreCase)) { throw ('Zip escape: ' + $e.FullName) }",
        "    if ($e.Name -eq 'hasp.exe') { [System.IO.Compression.ZipFileExtensions]::ExtractToFile($e, $dst, $true) }",
        "  }",
        "} finally { $z.Dispose() }",
      ].join("; ");
      execFileSync("powershell.exe", ["-NoProfile", "-Command", psScript], {
        stdio: "inherit",
        env: { ...process.env, HASP_ZIP: archive, HASP_DST: vendor },
      });
      const bin = path.join(vendor, "hasp.exe");
      if (!fs.existsSync(bin) || !fs.lstatSync(bin).isFile()) {
        throw new Error("Extracted hasp.exe missing or not a regular file");
      }
    } else {
      validateTarEntries(archive);
      execFileSync("tar", ["-xzf", archive, "-C", vendor], { stdio: "inherit" });
      const bin = path.join(vendor, "hasp");
      if (!fs.existsSync(bin) || !fs.lstatSync(bin).isFile()) {
        throw new Error("Extracted hasp binary missing or not a regular file");
      }
      fs.chmodSync(bin, 0o755);
    }
  } finally {
    if (fs.existsSync(archive)) fs.rmSync(archive, { force: true });
    if (fs.existsSync(sumsPath)) fs.rmSync(sumsPath, { force: true });
  }
}

main().catch((err) => {
  console.error(`hasp-desktop postinstall failed: ${err.message}`);
  process.exit(1);
});
