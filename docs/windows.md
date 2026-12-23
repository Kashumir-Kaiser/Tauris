# Tauris for Windows x64

## Install once

Double-click **Tauris-Setup-x64.exe**. This installs Tauris for your Windows account. Leave **Create desktop shortcut** and **Run Tauris** selected on the last page if you want both. The app also appears in Start. If Microsoft Edge WebView2 Runtime is missing, the installer downloads it from Microsoft. Have an internet connection available for that step.

Open **Tauris** from Start or the shortcut each day. An installed copy runs without Node, Rust, Git Bash or a terminal. Closing its window saves pending edits and leaves reminders running. Click the tray icon to reopen it. Right-click and choose **Quit Tauris** before switching to the browser version or upgrading. In Settings you can enable background startup at sign-in.

The default installation folder is `%LOCALAPPDATA%\Tauris`. The app, [MCP adapter](MCP.md), optional browser server and web assets stay together there. Your work lives separately in `%LOCALAPPDATA%\TaurisData` unless you set `TAURIS_DATA_DIR`. Both hosts use the same workspace. Only run one host at a time. For upgrades, make a [backup](guide.md) first and keep a copy on a separate drive.

## Connect ChatGPT once

Stop any old PowerShell tunnel with **Ctrl+C**. Choose **Settings → MCP access → Connect ChatGPT**, verify the tunnel ID and enter its restricted key in the Windows prompt. Leave background startup enabled to reconnect at sign-in. Keep your existing plugin. [Setup, testing and disconnection](MCP.md#windows-setup)

## Protect your work

Before an upgrade, choose **Settings → Local data → Back up now**. Keep the whole dated folder, including attachments. Quit Tauris from the tray before installing. The first launch also makes a local copy before a database upgrade.

For protection against drive failure, choose an existing folder on another physical drive. Quit Tauris, replace the example path below with your folder and run this once in PowerShell.

```powershell
$backup = 'D:\Tauris backups'
if (!(Test-Path -LiteralPath $backup -PathType Container)) { throw 'Create the backup folder first.' }
[Environment]::SetEnvironmentVariable('TAURIS_BACKUP_DIR', $backup, 'User')
```

Open Tauris from Start. In **Settings → Recovery**, check for **Second copy through save**. Use **Back up now** to make a complete snapshot on both drives. If the setting has not reached the app, sign out and back in. Allow space for the `history` folder and dated snapshots.

After a crash, reopen Tauris and review any offered drafts. Use **Settings → Recovery → View history** to recover a saved item or preview a whole workspace. To open recovery manually, quit Tauris from the tray and run these commands in PowerShell for the default install.

```powershell
$env:TAURIS_RECOVERY = '1'
try { Start-Process -FilePath (Join-Path $env:LOCALAPPDATA 'Tauris\tauris.exe') }
finally { Remove-Item Env:TAURIS_RECOVERY }
```

After restoring the workspace, restart Tauris and verify your files before turning MCP back on. See [backup and recovery](guide.md#backup-and-recovery) for retention and recovery from another drive.

## Build an installer from the project

1. Use the x64 [Node.js installer](https://nodejs.org/) with npm. Node 24 and 26 are suitable. If these tools are already installed, keep them.
2. Install the [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) workload **Desktop development with C++**. Include MSVC x64/x86 tools and the Windows 10 or 11 SDK. Install [Rust via rustup](https://rustup.rs/) with the stable x64 MSVC toolchain.
3. Extract the whole project into a writable folder such as `C:\Users\Ada\Tauris Project`. Double-click **Build Tauris.cmd** beside the README. The window shows progress. A first build needs internet access to download locked npm and Rust dependencies, the NSIS packaging tools and the pinned [OpenAI tunnel runtime](https://github.com/openai/tunnel-client). The build checks the archive and executable SHA-256 values in `src-tauri/tunnel-runtime.json`. The installer includes the upstream license and notices in the `tunnel` folder.
4. The build checks the x64 executables and opens the new installer. Keep `release\Tauris-Setup-x64.exe` to reinstall later. Builds from source are unsigned by default. Verify the origin of any installer before running it.

For an unattended build without starting the installer, run `npm run package:windows` from the project root. In Git Bash, `./tauris.sh build desktop` runs the same build. Repeat builds reuse Cargo artifacts and the installed Node packages when the lockfiles and tools still match.

## Troubleshooting

| What happened | What to check |
| --- | --- |
| Cargo or Rust is missing | The builder checks `%CARGO_HOME%\bin`, `%USERPROFILE%\.cargo\bin` and PATH. If Rust uses a different host, run `rustup toolchain install stable-x86_64-pc-windows-msvc` once. The builder selects it locally for this command. |
| Linker, SDK or library error | Use **Modify** in Visual Studio Installer and check the C++ workload, MSVC x64/x86 and Windows SDK. A tiny compile and link check runs before the npm install. |
| Dependency or NSIS download failed | Check network access, reopen the build command and read the first error. The previous installer stays in place after a failed build. |
| Workspace is already in use | Press **Ctrl+C** in the terminal running the browser server, or quit the other desktop copy from the tray. Reopen Tauris. Keep the workspace and its lock file intact. |
| Setup cannot replace a file | Quit Tauris from its tray menu, stop the browser server and close any MCP client using the installed adapter. Reopen the installer. |
| Desktop opens an empty workspace | Check **Settings** for the workspace path. If you previously set `TAURIS_DATA_DIR` only in a shell, Explorer may be using the default path. Use the same absolute directory for both the app and the adapter. |

## Verify a Windows release

Run `npm run test:windows-build` after installing the development dependencies to check the packaging configuration, cache and publication logic. On a Windows machine, install from a folder with spaces in its name and check the following in a test account.

- Launch from Start, then from the desktop. The same window should come forward. At 100%, 125%, 150% and 200% display scaling, start the app on a small display and verify that the title bar, bottom edge and taskbar remain accessible.
- Type a line in a draft, close immediately, then reopen from the tray. Verify the line is saved. Try **Quit Tauris** during an edit and check again after relaunch. Enable background startup, sign out and back in, then verify the tray icon appears without an open window.
- Schedule a reminder and close to the tray. Check the Windows notification. Open a copied Tauris link with the process stopped, then again while running. Both should open the intended item.
- With Tauris fully closed, start the installed `tauris-web.exe` in a terminal and open its printed loopback address. Launch the desktop app and check for the workspace-in-use message. Stop the server and reopen the app. Follow the [MCP guide](MCP.md) to check the installed adapter with access off and then on.

### Measure launch time

The following optional PowerShell check verifies installed files and measures from process launch to the first visible main-window handle. Windows reports this only after Tauris shows the window. To measure interaction separately, use a screen recording to time the first successful **Ctrl+K** search. Use the same workspace, display settings and power profile across comparisons.

```powershell
$folder = Join-Path $env:LOCALAPPDATA 'Tauris'
foreach ($item in 'tauris.exe','tauris-mcp.exe','tauris-web.exe','dist\index.html') {
    if (!(Test-Path -LiteralPath (Join-Path $folder $item))) { throw "Missing $item" }
}
if (Get-Process -Name tauris -ErrorAction SilentlyContinue) { throw 'Quit Tauris from the tray first.' }
$exe = Join-Path $folder 'tauris.exe'
$timer = [Diagnostics.Stopwatch]::StartNew()
$app = Start-Process -FilePath $exe -PassThru
do {
    Start-Sleep -Milliseconds 20
    $app.Refresh()
} until ($app.HasExited -or $app.MainWindowHandle -ne 0 -or $timer.Elapsed.TotalSeconds -gt 15)
$timer.Stop()
if ($app.HasExited -or !$app.MainWindowHandle) { throw 'No visible main window within 15 seconds.' }
"Window appeared in $($timer.ElapsedMilliseconds) ms"
```

Record the first launch after a restart separately from five repeat launches. Quit from the tray before each run and report the median repeat time. Measure tray reopen separately because it reuses the running process.
