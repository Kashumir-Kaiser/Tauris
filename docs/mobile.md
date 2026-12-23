# Tauris Mobile for Android

Read your active deadlines, documents and spreadsheets offline. The phone has no permission to write to your workspace. It can only read saved items. The phone has no MCP connection and does not receive notes, standalone research files, backups or revision history.

[Download the Android APK](https://github.com/Kashumir-Kaiser/Tauris/releases/latest/download/Tauris-Mobile.apk) · [Download the Windows installer](https://github.com/Kashumir-Kaiser/Tauris/releases/latest/download/Tauris-Setup-x64.exe)

## Pair once

1. In Tauris on Windows, choose **Settings → Local data → Back up now**. Quit Tauris from the system tray. Install the matching **Tauris-Setup-x64.exe** from version 1.1.0 or newer, then open it. Windows may warn that this installer is unsigned.
2. On Android 11 or later, set up a secure screen lock and install **Tauris-Mobile.apk**. Verify the source and checksum first. If your device allows installing apps from the browser or file manager, you can switch that permission off again after installation.
3. Connect both devices to the same trusted private network. The phone needs Wi-Fi. The PC can use Wi-Fi or Ethernet. Open **Settings → Phone access** in the desktop app, enable access and choose **Pair a phone**. If Windows asks, allow Tauris on **Private networks** only.
4. Unlock Tauris Mobile with your fingerprint, supported face unlock or device passcode. Tap **Scan pairing code**, allow the camera and local network permissions when requested, and scan the QR code on your PC. It expires after two minutes.
5. Check the phone name and click **Approve** on the PC. Keep the phone app open until the first sync finishes. Check the sync time before leaving home.

## Reading away from home

- **Deadlines** opens the agenda. Switch to Calendar or tap an item to open its linked work. Timed deadlines use your phone's local time. All-day dates stay on their original day.
- **Documents** supports text search, headings, reading size, embedded images and chart snapshots. A saved chart keeps the original numbers even if the linked sheet has since changed.
- **Sheets** supports scrolling, zoom and jumping to an address. Tap a cell to inspect the value and original formula. A missing formula result is marked unavailable. Open the sheet on your PC and refresh after calculation finishes.
- Use **Reading settings** for the theme. Your reading preferences stay on the phone. Each return to the app requires authentication.
- Open or return to the app on home Wi-Fi to refresh, or use the refresh button or pull down on the list. Your PC must be awake with Tauris running, including in the tray. The last complete copy stays readable while offline. Keep the app in the foreground during transfers. There is no background sync.

Only open deadlines, their linked documents and sheets, and standalone documents and sheets are included. Completing, archiving or trashing a deadline removes it and its linked items on the next successful sync.

## Privacy and troubleshooting

The QR code pins the PC's TLS certificate. Keep the code and the desktop file `phone-access.json` private. The app stores pairing information and offline contents encrypted under Android Keystore. It disables cloud backup and screenshots. Desktop backups exclude device access credentials.

- **PC not found.** Avoid guest networks, client isolation and VPNs that separate devices. The service uses TCP 42387 on the same private IPv4 subnet. Address rediscovery uses multicast DNS on UDP 5353. Do not forward these ports to the internet. A change of network with multicast blocked may require pairing again.
- **Sync interrupted.** Reconnect and refresh. Tauris switches to the new copy only after all changed items have been verified. Keep enough phone storage available for changes.
- **Lost or replaced phone.** Revoke the phone under desktop **Phone access**. This stops future reads. A disconnected device cannot be remotely wiped by Tauris. Use **Disconnect and erase** in the phone app or **Clear phone data** on its lock screen to erase the local copy.
- **Upgrades.** Install the new APK over the previous one. Android requires the same signing certificate. If Android policies restrict sideloading, use a supported installation method for your device. Never disable Play Protect.

## Developer commands

Normal desktop builds do not require Android tools. For the APK, install Node.js 24+, JDK 21 and Android SDK platform 37.0 with build tools 36.0.0 and platform tools. Set `ANDROID_HOME`. Use Bash in the project root.

```bash
./tauris.sh test android
./tauris.sh build android
```

The test command also uses stable Rust and Chromium. It checks the reader, the read-only service and Android test compilation. The **Android companion** workflow starts a separate test workspace and disposable emulator. Its screen-lock setup must never run on a personal phone.

Signing is local. Set `TAURIS_ANDROID_SIGNING_DIR` to the private directory containing your `release.p12` and `password` files. Only for an independent installation with a new signing identity, run `bash scripts/sign-android.sh --init` once. Keep a protected backup of that directory outside the checkout and never upload it as a build artifact. The installer and SHA-256 checksum are under `release/`. The Android build workflow exports an unsigned APK. Emulator tests use a disposable certificate. The [release workflow](releases.md) checks the locally signed APK against the tested build before publishing it.
