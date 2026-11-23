---
title: Validate the extracted scrcpy bundle before starting a Windows build
author: Shipengqi
date: 2026-11-23
branch: main
id: l-f197b21b
scope: repo
status: active
src: agent
touches:
  - ".github/workflows/flake-check.yml"
  - ".github/workflows/pull_request.yml"
  - scripts/prepare-binaries.mjs
---

## Decided
Require non-empty adb.exe, scrcpy.exe, and scrcpy-server after extraction and flattening. Use Windows' built-in tar.exe through execFile instead of a shell-wrapped PowerShell Expand-Archive command. A successful extractor exit is not proof that bundle resources exist.

## Tried and ruled out
The failed Windows e2e job identified the platform correctly and downloaded scrcpy v5.0.1, then printed Done with an empty file listing. The same upstream ZIP was inspected and successfully unpacked locally with all 16 expected files, ruling out an empty published archive. The e2e overlay only changes windows, so it does not remove the resource glob. The original script discarded the extractor output; the specific cause of that PowerShell no-output run cannot be recovered from its CI log.

## Watch out
Keep regression tests in both the Linux test job and Windows e2e jobs. Only Windows can confirm native tar.exe behavior and the complete Tauri/WebView2 e2e run. Do not loosen the production resource configuration just to accept an empty directory.

In the code: scripts/prepare-binaries.mjs; scripts/prepare-binaries.test.mjs; .github/workflows/pull_request.yml; .github/workflows/flake-check.yml. Incident: GitHub Actions run 45121804760, job 137517773826. Check with node --test scripts/prepare-binaries.test.mjs.
