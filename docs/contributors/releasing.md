# Releasing

MiniClue ships via a tag-triggered GitHub Actions workflow (`.github/workflows/main.yml`) that builds, signs, and notarizes macOS builds, then attaches all platform artifacts to a draft GitHub release for review before it goes public.

## Release flow

1. **Open a PR** that:
   - Bumps `version` in `src-tauri/tauri.conf.json` and `package.json` (and `Cargo.toml` if it declares its own version).
   - Moves the `[Unreleased]` section in `CHANGELOG.md` to a new dated version section (e.g. `[0.2.0] - 2026-08-04`), and adds a fresh empty `[Unreleased]` above it.
2. **Merge the PR into `main`.**
3. **Tag the merge commit and push the tag:**

   ```bash
   git checkout main && git pull
   git tag v0.2.0
   git push origin v0.2.0
   ```

   The tag version must match the `version` field bumped in step 1 — the workflow uses `${{ github.ref_name }}` as both the git tag and the release tag, so whatever you push is what gets released.

4. **CI builds automatically.** Pushing the tag triggers `publish-tauri`, which builds macOS (Apple Silicon), Linux, and Windows in parallel, and creates/updates a **draft** GitHub release for that tag with all bundles attached.
5. **Review the draft release** on GitHub once CI finishes (notarization is the slowest step, usually 10-30 minutes). Paste the relevant `CHANGELOG.md` section into the release notes if you want a nicer release body than the default.
6. **Click "Publish release."** The release — and every download link pointing at it — goes live at that moment, fully populated. There's no window where the release is public but missing assets, because the tag/release/build all happened before you publish.

Do not use GitHub's "Draft a new release" UI to create a **new** tag and publish in one step — that creates the tag and makes the release public simultaneously, before CI has built anything, leaving a broken download link until the build finishes. Always push the tag from git first (step 3), then use the GitHub UI only to review and publish the release CI already created.

## Stable download link

`tauri-action` is configured with `assetNamePattern: 'miniclue[ext]'`, so every release's macOS DMG is always named `miniclue.dmg` regardless of version. This means the landing page (or anywhere else) can link directly to:

```
https://github.com/miniclue/miniclue-desktop/releases/latest/download/miniclue.dmg
```

This URL always resolves to the DMG from the most recently **published** (non-draft, non-prerelease) release, and never needs to change.

One exception: the Linux AppImage is uploaded as `miniclue.AppImage`, not fully lowercase. Tauri's bundler names that extension `AppImage` itself, and `assetNamePattern`'s `[ext]` token is substituted as-is with no case control — forcing it fully lowercase would need an extra rename step after upload, which isn't worth it for a file nobody links to directly.

## macOS code signing and notarization

The macOS job imports a Developer ID Application certificate into a throwaway CI keychain and notarizes via an App Store Connect API key. This requires the following repository secrets (see `docs/contributors/README.md` maintainers or ask whoever holds the Apple Developer account for these):

| Secret | What it is |
|---|---|
| `APPLE_CERTIFICATE` | Base64-encoded `.p12` export of the Developer ID Application certificate |
| `APPLE_CERTIFICATE_PASSWORD` | Password set when exporting the `.p12` |
| `APPLE_SIGNING_IDENTITY` | Exact identity string, e.g. `Developer ID Application: Company Name (TEAMID)` |
| `KEYCHAIN_PASSWORD` | Random password used only for the throwaway CI keychain |
| `APPLE_API_ISSUER` | App Store Connect API Issuer ID |
| `APPLE_API_KEY` | App Store Connect API Key ID |
| `APPLE_API_KEY_FILE` | Base64-encoded `.p8` private key downloaded for that API key |

`src-tauri/entitlements.plist` grants the Hardened Runtime entitlements the app needs to actually run once signed: JIT/unsigned-executable-memory for the WebView's JS engine, and disabled library validation so the bundled `llama-server` sidecar can load its sibling `libggml-*`/`libllama`/`libmtmd` dylibs at runtime. If a signed, notarized build crashes on launch or local chat stops working while an unsigned dev build works fine, check this file first.

## Current platform scope

Only `aarch64-apple-darwin` (Apple Silicon) is built for macOS. The bundled `llama-server` sidecar and its `libggml-*`/`libllama`/`libmtmd`/`libpdfium` dylibs are currently arm64-only — there's no `x86_64-apple-darwin` build of any of them. Adding Intel support means sourcing or building x86_64 versions of all of those first; it's not just a config change.
