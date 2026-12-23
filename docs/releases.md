# Publishing Tauris

For a routine update, [download the latest Windows installer or Android APK](https://github.com/Kashumir-Kaiser/Tauris/releases/latest). Back up and quit Tauris on Windows first. Install the new APK over the existing Android app.

## Cut a release

On the trusted signing computer, start from a clean, current checkout of `main`. Run this command with the next version number.

```bash
./tauris.sh release 1.1.2
```

This example would publish 1.1.2. The command signs locally, submits a version commit to GitHub under the authenticated maintainer’s account and prints its link. [Release Tauris](https://github.com/Kashumir-Kaiser/Tauris/actions/workflows/publish-windows.yml) finishes the release. Ordinary pushes do not publish installers.

The checkout stays unchanged. Use `git pull --ff-only` after the version commit. To rehearse the build and signature checks without sending changes to GitHub, use `python3 scripts/cut-release.py 1.1.2 --dry-run`.

### One-time setup

- Use the [Android build prerequisites](mobile.md#developer-commands), Python 3.11+, Git, tar and the GitHub CLI. Sign in with `gh auth login` using the repository maintainer account. Confirm access with `gh auth status`.
- Set `TAURIS_ANDROID_SIGNING_DIR` to the **absolute** path of the original private signing directory outside the repository. Keep a separate secure backup. Losing the key prevents updates over the installed Android app.
- Keep GitHub Actions enabled. Only the final publishing job needs permission to write repository contents.

### What runs

1. A temporary copy gets the new version in the JavaScript, Tauri and Rust manifests and lockfiles. The command verifies the APK package, version and original signing certificate on the signing computer.
2. The signed, distributable APK goes to GitHub as a Git blob. Its object ID travels in the commit message. The Git tree contains only the five updated version files for this change. GitHub refuses the commit if `main` moved during the build.
3. GitHub builds both platforms, tests a fresh Windows installation, runs the Android emulator and runs the desktop regression suite. It checks that every signed APK entry matches the independent Android build, except for the signature files.
4. The publisher verifies the draft assets, publishes both installers and SHA-256 checksums together, then downloads the public files to verify them. Tags use the form `v1.1.2`.

### If a run stops

Fix a transient runner error with **Re-run failed jobs** on the same workflow run. The publisher can resume its own draft. It refuses to replace published files or reuse a different commit’s draft. If the source or the signing input needs to change, commit the fix and cut a higher version. Check the release page before announcing an update.
