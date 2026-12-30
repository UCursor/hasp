#!/usr/bin/env node
"use strict";

const { spawnSync } = require("child_process");
const fs = require("fs");
const path = require("path");

const exeName = process.platform === "win32" ? "hasp.exe" : "hasp";
const binPath = path.join(__dirname, "..", "vendor", exeName);

if (!fs.existsSync(binPath)) {
  console.error(
    `hasp binary not found at ${binPath}. Run 'npm rebuild hasp-desktop' or download from https://github.com/UCursor/hasp/releases.`
  );
  process.exit(1);
}

const res = spawnSync(binPath, process.argv.slice(2), { stdio: "inherit" });
if (res.error) {
  console.error(res.error.message);
  process.exit(1);
}
process.exit(res.status === null ? 1 : res.status);
