# Using Tauris

[Quick start](../README.md) · [Connect ChatGPT or Codex](MCP.md) · [Sheets](#sheets-and-finance) · [Backup and recovery](#backup-and-recovery) · [Tests](#tests)

## Navigation

Use the button beside **Tauris** or press **Ctrl + \\** to switch between the full sidebar and a strip of icons. Hover or focus an icon for its label. Tauris remembers your preference on this device. In a narrow window, use the menu button to open navigation and **Escape** to close it.

Pin a project from **Projects** or from its title bar. **Quick access** shows pinned projects first, then recent projects that fit. **All projects** opens the searchable list. A sidebar pin leaves the project map unchanged.

Press **Ctrl + K** to find recent work or search across the workspace. Move through results with the arrow keys and press **Enter** to open one. In a narrow document or spreadsheet, **More tools** holds the commands that don’t fit in the toolbar.

## Projects

Open **Projects** in the sidebar. Create a project and start with a document or sheet. Use **Add existing** to share the same item with another project. Changes to the item appear everywhere. Its map position, label, group and pin belong to each project separately.

- **Overview** shows pinned items, recent work, deadlines and unresolved issues. Use **Workspace** to find, create or connect items. To give an existing draft its first due date, open it and choose **Edit document → Add deadline to this document**. Its title, word goal, history, pending suggestions and notes stay with it. Use **Connections** to relate work to additional deadlines.
- **Map** shows links from current citations, internal links, embedded sheet figures, issues and their supporting material. Type `[[` in a draft to link to an item. Open **Connections** to inspect backlinks or add a labeled link to a specific page, slide or range. Remove an automatic link by editing its source.
- Drag a card to move it. Select it to edit the map label, set a group, pin it to Overview or limit the map to one or two steps. Filter the map by item or connection type. The grouped view preserves your free layout. **Items** lists the same entries without using the canvas.

The design combines the ideas behind Obsidian’s [internal links](https://help.obsidian.md/links), [backlinks](https://help.obsidian.md/plugins/backlinks), [graph](https://help.obsidian.md/plugins/graph) and [Canvas](https://help.obsidian.md/plugins/canvas) in a single project map. Tauris stores links by item ID, so renaming a title leaves links intact.

### Books, lectures and saved links

Use **Library → Upload files**. Keep the app open while it builds a local search index. Search for a term and select a match to open its page or slide. Select text and choose **Save quote** to retain the excerpt and location. Write your interpretation separately.

| Material | What you can read or search |
| --- | --- |
| PDF | Pages and extracted text. On a scan, choose **Run English OCR** for the displayed page. |
| PowerPoint (.pptx) | Slide text, speaker notes and embedded pictures. OCR is available per picture. For exact layout, upload a PDF export and link it to the deck through **Connections**. |
| PNG and JPEG | View the picture or run OCR on demand. |
| EPUB, Markdown and plain text | Search extracted chapters or sections. |
| Other files | Keep a local attachment for reference. Text extraction depends on the format. |
| Research URLs | **Add link** saves a bookmark. Add your notes or quotations, then use **Attach file** for a searchable offline PDF. Tauris never fetches the article automatically. |

Files can be up to 256 MiB each. Larger books may need splitting at 25,000 pages, 256 KiB of text per page or 128 MiB of text per source. Keep an original copy of your files. Local English OCR runs only when requested, and the result is labeled. Verify extracted figures and quotations against the original. ChatGPT can also look at a picture or page on request through [MCP](MCP.md#work-on-a-highlight). Its interpretation can be saved in a linked note.

### Highlight an issue

1. Select text or a figure in a document, or a cell range in a sheet. Choose **Add issue** or use **Ctrl/Cmd + Alt + M** in the document. Describe what needs checking. Use **Add context** to point to supporting work, then **Create issue**.
2. Choose **Focus for ChatGPT** and ask about the highlighted problem. Focus stays set until you change it or clear it in the sidebar. It gives ChatGPT a starting point when you ask. It does not send a message or limit access to that project.
3. Read the discussion and any suggested edit. Accept or reject changes in Tauris. Mark the issue resolved separately when satisfied. If the selection has changed, compare **Saved context** with the current text or cells, choose **Reattach**, and request a new suggestion.

## Plan and write

| Task | How |
| --- | --- |
| Create | Press **N** outside the editor. Choose a project, due date, optional time, time zone, word target and reminders. Creating from **Today** opens the draft. Use **+** beside **Quick access** to add a project. |
| Schedule | Drag a deadline in **Calendar**, or focus it and press **Shift + Left/Right** for one day or **Shift + Up/Down** for one week. Add a work session to reserve writing time. |
| Find | **Ctrl/Cmd + K** searches projects, deadlines, drafts, sheet titles, notes, issues and indexed passages. Click a deadline to open its draft. |
| Write | Type **/** at the start of a paragraph to insert a block. Tauris autosaves. **Ctrl/Cmd + S** saves immediately. **Version history** restores earlier drafts as new revisions. |
| Cite | In **Research**, save a quotation, source, page, interpretation, tags and optional file up to 32 MB. Type **@** to cite it. Click a citation to see the preserved excerpt, even after editing the note. |
| Review | Accept or reject AI proposals in **Suggested edits**. Ask for a fresh suggestion if the draft has changed. |
| Export | Use **Export** in a draft or **Download** in a sheet. See [file formats](#downloads). |

Use **Documents** to complete, reopen, archive or trash deadlines. Recover them from **Archive → Archived** or **Archive → Trash**. Daily maintenance removes trashed deadlines after 30 days. Older backups may still contain them.

Switch themes with the sun or moon. **Settings → Appearance** offers **Light**, **Dark** and **System** (default). Printed pages stay light.

## Sheets and finance

Choose **Sheets** in the sidebar. Start with a blank sheet, import data or use one of five templates. Each template opens a new editable copy with sample figures. Opening **Sheets for this deadline** from a draft links new sheets to that deadline.

- **Enter data.** Click a cell and type, or double-click to edit its contents. Press **Enter** to move down and **Tab** to move right. The formula bar shows the stored entry. Start a formula with `=` and use `$` to lock references, as in `=A2*$B$1`. Prefix a literal formula with an apostrophe.
- **Work with ranges.** Drag over cells or enter a range such as `A1:C12` in the address box. Copy and paste tabular data, drag column borders to resize, or select a source row and the rows below it and choose **Fill down**. Sort moves only the selected columns. Use **Ctrl/Cmd + Z** to undo.
- **Run calculations.** Open **Functions** to search by name or category. Use `=NPV(8%,B3:B7)+B2` with the initial investment in B2 as a negative amount. For dated payments, use `=XIRR(B2:B7,A2:A7)` with ISO dates such as `2027-01-01`. Match interest rates to payment periods. Currency and accounting use USD. Formatting changes display precision. Use `ROUND` when the underlying amounts must be rounded.
- **Find X.** In **Loan calculator**, set the target cell to `B7`, target value to `100`, and changing cell to `B3`. Choose **Solve** to preview a principal of about $1,161.89. Nothing changes until you choose **Apply**. Goal Seek varies one numeric input. For a formula with several roots, try a different starting value.

The grid spans A1 through CV10000. Each sheet can hold up to 50,000 populated cells, 4,096 characters per cell and 4 MB of sheet data. Import accepts CSV, TSV, TXT and the first worksheet of an XLSX file up to 8 MB. Review warnings after importing a workbook. Unsupported formulas may use cached values. Macros, external links, embedded drawings and cross-sheet calculations do not carry over.

### Move evidence between sheets and drafts

1. Select a range and choose **Send to doc**. For a chart, open **Chart**, check the range, choose **Line** or **Bar**, then **Send to document**. Pick a draft. A linked draft appears first. From a draft you can also choose **Insert → From Sheets**.
2. The figure keeps a snapshot of the saved revision, including values and formulas. **Open sheet** returns to the calculations. **Update** replaces the snapshot when the source has changed. Removing the sheet leaves the snapshot intact. The research trail includes the original entries. A figure can cover up to 500 cells across 20 columns and 100 rows.
3. Select **Picture** to attach a PNG or JPEG up to 8 MB or reuse an existing document picture. In a draft, use **Insert** to upload a picture or choose an image cell. The same local attachment can appear in both places.

With [MCP access](MCP.md#work-with-sheets) enabled, an assistant can create a sheet and read saved formulas and results. It proposes changes to existing cells and drafts for review. You can continue typing while a proposal is pending. If you change a proposed cell, Tauris blocks the entire conflicting proposal. Ask the assistant to read the latest revision before trying again. Across browser windows, unrelated sheet edits merge on save. For a conflict, **Save a copy** preserves the local version separately.

### Downloads

| Workspace | Formats |
| --- | --- |
| Sheets | Excel workbook (XLSX), PDF, CSV, TSV and plain text (TXT) |
| Documents | Word (DOCX), PDF, HTML, TXT, Markdown, CSV and a Markdown research trail |

Use XLSX to retain supported formulas. CSV, TSV and TXT contain results. Document CSV exports tables or, when there are none, the document outline. For a very large sheet, use XLSX or CSV instead of PDF. If a script needs a different font in a document PDF, try **Print…** with your system fonts. Browser downloads use your normal download location. Desktop exports go into the local workspace’s `exports/` folder.

## Reminders

Timed deadlines default to alerts 24 hours and 2 hours before the deadline. Date-only alerts default to 9 AM on the due date in the saved time zone and 24 hours earlier. Change the offsets, choose a specific time or remove all reminders. Tauris skips past offsets on creation. If a clock change skips or repeats your chosen time, choose another time.

- **Browser** — Keep the server and tab open. Allow notifications under **Settings → Reminders** or in the browser’s site settings.
- **Desktop** — Closing the window leaves Tauris running in the tray. Enable **Start in the background when I sign in** if desired. **Quit** in the tray stops the app.

Use **Send test** to check delivery. Focus settings can silence alerts. A sleeping or powered-off computer misses on-time alerts. Tauris groups pending reminders by deadline on resume.

## Backup and recovery

**Settings → Local data** shows the active workspace. The defaults depend on your operating system.

| System | Directory |
| --- | --- |
| Windows | `%LOCALAPPDATA%\TaurisData` |
| macOS | `~/Library/Application Support/Tauris` |
| Linux | `$XDG_DATA_HOME/Tauris` or `~/.local/share/Tauris` |

Protect the workspace and backups with your OS account and disk encryption. Tauris stores files without application-level encryption. Never share `bridge.json` or expose the local browser port publicly.

1. Choose **Back up now**. Copy the entire dated folder from `backups/`, including `tauris.db`, `attachments/` and `manifest.json`.
2. Place it in the destination workspace’s `backups/` directory. If the original database cannot open, use a new empty workspace via `TAURIS_DATA_DIR`. Keep the damaged copy until you verify recovery.
3. Start Tauris. In **Settings → Restore points**, select **Restore** for a trusted snapshot. Tauris verifies the database and attachments, backs up your current workspace and disables MCP. Check a draft, citation and attachment before reconnecting.

Tauris makes a safety copy before upgrading an older workspace. Automatic backups include project layouts, source attachments, indexed passages and issue threads. Tauris backs up saved work daily while active. It keeps the latest seven automatic backups, one per week for four weeks and one per month for six months. Manual, pre-restore and secondary copies stay available independently.

## Packaged builds

Quit the desktop app before running the web server against the same workspace, and vice versa.

- **Windows x64** — Double-click `Tauris-Setup-x64.exe`. If you have the source project, double-click `Build Tauris.cmd` to build and open the installer. Then use the **Tauris** shortcut. See [Windows setup](windows.md).
- **Debian-based x86-64 Linux** — Open the `.deb` in the software installer. Launch **Tauris**. The package includes `tauris-web` and `tauris-mcp`.
- **Standalone browser version** — Extract `Tauris-linux-x64.tar.gz`, run `./tauris-web` inside the extracted folder and open the printed address. Keep `dist/` beside both executables.
- **From source** — After `./tauris.sh build`, copy the project’s `dist/` directory and both executables from `src-tauri/target/release/` into one folder. Windows executables end in `.exe`.
- **Desktop packaging** — Install [Tauri’s platform prerequisites](https://v2.tauri.app/start/prerequisites/). Run `./tauris.sh build desktop` for a Windows installer in `release/` or a Debian package or macOS app in `src-tauri/target/release/bundle/`.

On Windows, Git Bash is optional for running the `tauris.sh` commands. If a ZIP lost executable permissions, use `bash tauris.sh`.

## Optional settings

Set variables before launch. For example, `TAURIS_PORT=4000 ./tauris.sh start` changes the browser port for one run.

| Variable | Purpose |
| --- | --- |
| `TAURIS_DATA_DIR` | Workspace directory. Give the MCP adapter the same absolute path. |
| `TAURIS_BACKUP_DIR` | Existing absolute directory for extra manual and automatic copies. Prefer a separate drive. |
| `TAURIS_PORT` | Browser port on `127.0.0.1`, default `3210`. |
| `TAURIS_DIST` | Browser asset directory containing the built `index.html`. |
| `CHROMIUM_PATH` | Browser executable for tests. |

## Tests

Run from the project folder. The launcher isolates test data and ignores configured workspace and backup paths. The portable suite uses Python 3, rustfmt and Clippy alongside the [source prerequisites](../README.md). Browser tests use installed Chromium or Chrome when available, otherwise Playwright downloads headless Chromium.

| Command | Coverage |
| --- | --- |
| `./tauris.sh test` | Portable formatting, lint, types, unit, MCP and browser checks |
| `./tauris.sh test quick` | Types, frontend and Rust tests without a browser |
| `./tauris.sh test mcp` | Local MCP integration without an account |
| `./tauris.sh test browser` | Browser workflows and contrast |
| `./tauris.sh test desktop` | Desktop Rust checks and tests |
| `./tauris.sh test native` | Linux desktop smoke test |
| `./tauris.sh test perf` | Optimized startup queries, 10,000 deadlines, 50,000 notes and a 30,000-word draft, plus 10,000 project items, 50,000 links and 100,000 indexed pages |
| `TAURIS_PERF_QUICK=1 ./tauris.sh test perf` | Smaller benchmark dataset |

The Linux smoke test needs the desktop prerequisites, Xvfb, xauth, D-Bus, xdotool, ImageMagick, Tesseract with English data and Python 3.

On the supplied Linux cloud computer, run `source /workspace/tauris-tools/env.sh` once per shell. For its isolated WebKit libraries, use `/workspace/tauris-tools/with-sdk ./tauris.sh test native`.
