# F-Droid

Blether is prepared for [F-Droid](https://f-droid.org/), which builds apps from their source.
Submitting it is a merge request to [fdroiddata](https://gitlab.com/fdroid/fdroiddata) from the
maintainer's GitLab account.

## What is in this repository

- **The listing:** [`fastlane/metadata/android/en-US`](../fastlane/metadata/android/en-US): the
  title, short and full descriptions, the icon, phone screenshots, and a changelog per version
  code (`changelogs/<versionCode>.txt`, written by `scripts/release.sh` from the release's
  summary). F-Droid reads it from the tagged commit.
- **The version code:** `bundle.android.versionCode` in `src-tauri/tauri.conf.json`, set by
  `scripts/release.sh` (from [`scripts/android-version-code.sh`](../scripts/android-version-code.sh):
  `(X·10⁶ + Y·10³ + Z)·1000 + 999` for `X.Y.Z`). F-Droid's update check reads it there.
- **The build recipe:** [`packaging/fdroid/io.github.sekhnat.Blether.yml`](../packaging/fdroid/io.github.sekhnat.Blether.yml),
  a draft of the file that goes in fdroiddata as `metadata/io.github.sekhnat.Blether.yml`.

## The build

F-Droid builds the arm64 APK as CI does, unsigned (F-Droid signs it):

1. Rust (stable, with the `aarch64-linux-android` target) through rustup, the Android NDK, and
   Node with pnpm.
2. `pnpm -C ui install --frozen-lockfile`, then
   `cargo tauri android build --apk --split-per-abi --target aarch64` from the repository root.
3. The APK is `src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release-unsigned.apk`.

The recipe is a draft: run it with `fdroid build -v -l io.github.sekhnat.Blether` in a
[fdroidserver](https://gitlab.com/fdroid/fdroidserver) build environment before submitting, and
expect F-Droid's reviewers to adjust how Rust and pnpm are provided.

## Things F-Droid checks

- **No proprietary libraries:** the app uses AndroidX (including `androidx.biometric` for the
  app lock) and Tauri; no Google Play Services or Firebase.
- **Network:** Blether connects only to the WeeChat relays the user sets up, the media they open
  and, if turned on, GitHub for the update check (Settings → About, off by default). F-Droid
  builds can keep that check: it only offers a download, and F-Droid users update through F-Droid.
- **Reproducibility** is not set up: F-Droid signs the APK with its own key, so the F-Droid build
  and the GitHub APKs do not install over each other.
