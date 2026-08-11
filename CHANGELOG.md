# Changelog

All notable changes to MiniClue will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

### Changed

### Fixed

## [0.1.6] - 2026-08-11

### Changed

- Refreshed the cloud model catalog (OpenAI, Gemini, Anthropic, xAI, DeepSeek) with current provider model IDs, and updated the aux model mappings used for lightweight background requests to match. Existing configs whose stored model preferences reference none of the current catalog IDs (e.g. after this update) are now automatically re-initialized with the new defaults on next launch, instead of showing every model as disabled.

## [0.1.5] - 2026-08-10

### Added

- Auto-updater: the app checks for a new version on launch and, if one is available, shows a popup letting you download and install it without leaving the app (Update → download progress → Restart). Update artifacts are signed and verified against a bundled public key; releases are published the same way as before, via the existing GitHub Actions release pipeline.

## [0.1.4] - 2026-08-09

### Added

- A "Retry Processing" button on the "Processing Failed" screen, backed by a new `retry_document_processing` command that reprocesses the existing PDF in place (clearing any partial pages/chunks/embeddings from the failed attempt first) — no need to delete and re-upload.

### Changed

- The "Processing Failed" screen now shows a plain-language explanation of what went wrong (e.g. unreadable PDF vs. local embedding service issue) along with an expandable "Show technical details" section with the raw error, instead of only a generic message.

### Fixed

- Fixed documents failing to process ("Processing Failed") when imported within the first few seconds after launching the app. The embedding pipeline called the bundled `llama-server` embed sidecar without waiting for it to finish warming up, and connection-refused errors from the embed request were never retried (only HTTP 503/429 were). Document processing now waits for the embed server to report ready before starting, and the embed request itself also retries on connection/timeout errors with backoff.

## [0.1.3] - 2026-08-09

### Fixed

- Fixed a second cause of the embedding/local chat servers failing to start in packaged macOS builds, still present after [0.1.2](#012---2026-08-09)'s rpath fix. The dylib install-name rewrite step in `build.rs` rewrote *every* absolute-path `.dylib` dependency it found via `otool -L`, including system libraries (`/usr/lib/libc++.1.dylib`, `/usr/lib/libSystem.B.dylib`) that are never bundled into `Resources/binaries`. This pointed the sidecar at nonexistent files and crashed it on load. The rewrite now skips paths under `/usr/lib/` and `/System/Library/`, leaving system libraries to resolve from the dyld shared cache as normal.

## [0.1.2] - 2026-08-09

### Changed

- Release title is now just the version tag (e.g. `v0.1.1`) instead of `MiniClue v0.1.1`.
- Release assets are now lowercase (e.g. `miniclue.dmg` instead of `MiniClue.dmg`), except the Linux AppImage (`miniclue.AppImage`) whose extension casing is set by Tauri's bundler. The landing page's download link was updated to match.
- Release creation is now a separate CI job that runs once before the platform build matrix, and each platform uploads to that release by id. Previously each platform's job independently tried to find-or-create the release for a new tag, which could race and produce duplicate draft releases for the same tag.

### Fixed

- Fixed the embedding and local chat servers failing to start in packaged macOS builds (`Failed` status in Settings), while working fine in `bun run dev`. The bundled `llama-server` sidecar loads its companion libraries (`libggml*`, `libllama*`, `libmtmd*`) via `@rpath`, but only had `@loader_path` in its search path — which resolves correctly in dev (sidecar and libs sit in the same folder) but not in the packaged app (sidecar is in `Contents/MacOS`, libs are in `Contents/Resources/binaries`). Added the missing rpath at build time so packaged builds resolve the libraries correctly.

## [0.1.1] - 2026-08-04

### Fixed

- Fixed the release workflow's asset naming input (`releaseAssetNamePattern` → `assetNamePattern`), so the macOS DMG is uploaded as a stable `MiniClue.dmg` instead of a versioned filename. No app changes.

## [0.1.0] - 2026-08-04

### Added

- Initial release.
