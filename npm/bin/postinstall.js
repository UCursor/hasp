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

async function main() {
  const asset = assetName();
  const base = `https://github.com/${REPO}/releases/download/${VERSION}`;
  const vendor = path.join(__dirname, "..", "vendor");
  fs.mkdirSync(vendor, { recursive: true });
  const archive = path.join(vendor, asset);

  console.log(`Downloading ${asset} (${VERSION})...`);
  await download(`${base}/${asset}`, archive);

  // Verify SHA-256 against SHA256SUMS.txt if published
  const sumsPath = path.join(vendor, "SHA256SUMS.txt");
  try {
    await download(`${base}/SHA256SUMS.txt`, sumsPath);
    const lines = fs.readFileSync(sumsPath, "utf8").split(/\r?\n/);
    const hit = lines.find((l) => l.trim().endsWith(asset));
    if (hit) {
      const expected = hit.trim().split(/\s+/)[0].toLowerCase();
      const actual = sha256(archive);
      if (actual !== expected) {
        throw new Error(`SHA-256 mismatch for ${asset}: expected ${expected}, got ${actual}`);
      }
      console.log("SHA-256 verified.");
    }
  } catch (err) {
    if (err.message.includes("SHA-256 mismatch")) throw err;
  }

  if (asset.endsWith(".zip")) {
    execFileSync(
      "powershell.exe",
      ["-NoProfile", "-Command", `Expand-Archive -LiteralPath '${archive}' -DestinationPath '${vendor}' -Force`],
      { stdio: "inherit" }
    );
  } else {
    execFileSync("tar", ["-xzf", archive, "-C", vendor], { stdio: "inherit" });
    const bin = path.join(vendor, "hasp");
    if (fs.existsSync(bin)) fs.chmodSync(bin, 0o755);
  }

  fs.rmSync(archive, { force: true });
  if (fs.existsSync(sumsPath)) fs.rmSync(sumsPath, { force: true });
}

main().catch((err) => {
  console.error(`hasp-desktop postinstall failed: ${err.message}`);
  process.exit(1);
});
