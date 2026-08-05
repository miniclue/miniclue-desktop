# Changelog

All notable changes to MiniClue will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

### Changed

- Release title is now just the version tag (e.g. `v0.1.1`) instead of `MiniClue v0.1.1`.
- Release assets are now lowercase (e.g. `miniclue.dmg` instead of `MiniClue.dmg`), except the Linux AppImage (`miniclue.AppImage`) whose extension casing is set by Tauri's bundler. The landing page's download link was updated to match.
- Release creation is now a separate CI job that runs once before the platform build matrix, and each platform uploads to that release by id. Previously each platform's job independently tried to find-or-create the release for a new tag, which could race and produce duplicate draft releases for the same tag.

### Fixed

## [0.1.1] - 2026-08-04

### Fixed

- Fixed the release workflow's asset naming input (`releaseAssetNamePattern` → `assetNamePattern`), so the macOS DMG is uploaded as a stable `MiniClue.dmg` instead of a versioned filename. No app changes.

## [0.1.0] - 2026-08-04

### Added

- Initial release.
