<p align="center"><img src="assets/ClothesRack.png" width="96" height="96" alt="ClothesRack icon"></p>

# ClothesRack for Windows

A native Windows 10/11 x64 tray app for screenshots, desktop pins, notes and shortcuts. Drag items to a rack at the top of the screen. Built in Rust with Win32 and GDI+. No browser runtime is required.

[Installer](https://github.com/weisun23/ClothesRack-Rust/releases/latest/download/ClothesRackSetup.exe) · [Portable EXE](https://github.com/weisun23/ClothesRack-Rust/releases/latest/download/ClothesRack.exe) · [All releases](https://github.com/weisun23/ClothesRack-Rust/releases) · [中文](README.md)

![Home screen with previews turned off](docs/images/en-home.png)

## Get started

1. Run the installer or open the portable program. Existing Rust installations keep their data and startup preferences.
2. To use English, open **偏好设置 → 常规 → 界面语言 → English**. The main interface supports English. The installer and some messages are still in Chinese.
3. Press **Ctrl+Alt+S** and select a region. Press **Enter** to copy, **F3** to pin it, or **L** to start scrolling inside the selected area. **F7** pauses scrolling and **F8** finishes.
4. Press **Ctrl+Alt+T** to open the rack. Drag in images, files, folders or shortcuts. Drag along or between rods to reorder. Hover over an image for a larger preview. Use **Ctrl+Alt+Space** to search.

## What's new in [5.1.0](https://github.com/weisun23/ClothesRack-Rust/releases/tag/v5.1.0)

Press **Ctrl+K** in the main panel and use **Tab** to switch between search, key bindings and clipboard history. Drop a folder on a key to open it from the current workspace. Right-click Tools on the rack to customize drop actions, assign up to five favorite tools, or enable text drops.

You can now attach images to notes, select text on a static pin with **Y**, group annotations with **Ctrl+G**, and choose a direction before scrolling. Windows file search, clipboard source tracking, hot corners and the Explorer menu are opt-in. WAV transcription uses a local speech recognizer. Windows voice typing requires confirmation and uses an online service. [Desktop guide in Chinese](docs/使用手册.md#桌面工作流)

## What's new in [5.0.1](https://github.com/weisun23/ClothesRack-Rust/releases/tag/v5.0.1)

After a background launch, **New scene** now shows the name field and gives it keyboard focus. Press Enter to create a scene or Esc to return to the previous window.

## What's new in [5.0.0](https://github.com/weisun23/ClothesRack-Rust/releases/tag/v5.0.0)

Upgrade through Settings or run the installer above. Your records, shortcuts and startup preference carry over.

- Right-click an image, file or link to add a note, set a reminder or mark progress. Name a stack, pick a cover and save searches for repeated tasks.
- Choose one of five preview positions. Local file and link previews are opt-in. Read spreadsheets, PDF pages, text, JSON, folder and ZIP listings, or scrub muted video frames. PDF and video rely on Windows components.
- Mix ornaments, clips and textures in Materials. Import a static `.racktheme` file, choose a local PNG or set a daily or day/night rotation. See the [theme guide and sample](docs/主题制作.md).
- Keep individual settings for each scene, hang tool results next to the original, review session history and restore selected missing records.
- The optional presentation guard uses system signals or a foreground program you choose. Check the screen before you share. Exit presentation mode from the tray.

## Quick note

- Drag any edge or corner to resize Quick note. Adjust the width alone to keep automatic height. Once you set the height, long notes scroll inside the window.
- Drag the title bar to move the window. New and existing notes share the last size and position. Press **Esc** while dragging to cancel.
- Double-click the dots in the bottom-right corner to restore the default width and automatic height. Double-click the title bar to center the window without changing its size.
- Click the pencil on the envelope or press **Ctrl+Alt+N** to write a quick note. Use **Tab** to switch rods and **Ctrl+Enter** to save and hang it. Change this shortcut in Settings.
- Click the body of a hanging note to edit it in place. To copy it, right-click and choose **Copy text**. Saving in Quick note leaves the clipboard untouched.
- Press **Esc** or switch windows to keep a draft in memory. Reopen the same note to resume. Unsaved drafts expire when the app exits.

![Quick note in the Windows app](docs/images/en-quick-note.png)

## Materials and seasons

- **Materials** now includes 105 designs in 17 collections, plus 16 original styles under **Essentials**. All 121 work offline. Matching ornaments fill the open ends of each line. When space runs out, look for miniature charms between items and on the clips.
- Open **Seasons** to select a spring, summer, autumn or winter scene. **Auto seasons** switches in March, June, September and December using the local clock. The option is off by default. Selecting a card manually turns it off.
- Open **Games** and select **Pixel Quest** to hang a little fox, coins, pipes, bricks and a finish flag along the line.
- Open a collection, hover over a card to preview it, then click to apply it to the rack. Scenes can have independent settings. Select the current style at the top of the gallery to find it again. Press **Esc** to go back.
- **Link panel** matches the sidebar, buttons and toolbox to your rack. Turn it off to restore your previous accent. Dark mode and light mode remain independent. The app keeps a manual accent on upgrade.

![Theme collections in the native Windows panel](docs/images/en-materials.png)

## More ways to use the rack

- Pin the rack open and click through the empty space around it. Export selected items with **Ctrl+S** or group similar pictures. In Materials, preview a custom cord with different colors, widths, curves, textures and clips.
- Use **Trim recording** to keep multiple segments or cut a section from the middle. The green bars show which segments will be exported. Select the cover frame on the timeline and fine-tune it with the arrow keys. Masks cover all frames, including the cover image, and leave the audio intact.
- Click a recognized line for its source region. Use the arrow keys to review table cells and **Shift** to select a range. Identical first rows stay in the grid for review. Compare translations in a separate window.
- In **LAN transfer**, the receiver manually starts a two-minute listener on a private IPv4 subnet. Enter the displayed address on the sender, compare the whole code on both screens and confirm on both devices. The receiver reviews the file names and sizes before choosing a folder. Use only on trusted networks. Up to 64 files and 4 GiB per transfer. The app does not scan for devices. [View the transfer window](docs/images/en-tool-128.png).

## Screenshots, recording and tools

- Capture a region, review the recognized cells and export to XLSX, CSV or TSV. For translation, start with the built-in Chinese–English glossary or import your own TSV. Connecting to an OpenAI-compatible service requires explicit review before each request. Only the approved text and translation parameters are sent. Keys stay in Windows Credential Manager.
- Record a region, window or monitor as MP4 or GIF. The microphone, system audio and shortcut overlay start off. Use the timeline and drag a crop box to save a separate clip.
- Open a sticky note from the text history, check off tasks or set a reminder. The file shelf can collect files from different folders and copy or zip them together. Tools now offers 139 entries, including reusable workflows.

![Changing rack layers and materials](docs/images/挂架演示-4.4.gif)

- Press **Ctrl+K** in the main panel for the launcher. Search tools, tags and records or enter a calculation. Assign global shortcuts for the launcher and toolbox in Settings.
- Ctrl-click or Ctrl-drag on the rack to select multiple items. Press **Ctrl+G** to stack items on one rod. Drag images and notes back to the basket or envelope to detach them.
- In the capture menu, use a magnifier, spotlight, frame or watermark. **Ctrl+Shift+E** saves an editable project. It can expose the original selection under masks. Share a checked, flattened PNG instead.
- The toolbox opens in a centered window and remembers its size, position and maximized state. The rack preview hides when you switch away from appearance settings and returns when you switch back.
- Use tabs or separate tool windows for local XLSX, JSON, Markdown, YAML, image and file processing. History recovery and text workspace recovery are separate opt-in features.

## Common tasks

| Task | How to do it |
| --- | --- |
| Preview a search result | Hover over an image to see it beside the panel. Switch rows or leave to dismiss it. Use the taskbar to return to the main panel. |
| Manage history | Under **Settings → Data**, set image and note retention separately. You can require the list to exceed a count before removing old entries. Both rules default to off. Image files stay on disk. |
| Drag an item out | Left-drag to another app or Explorer. Right-drag to pin at the pointer. Files become path labels when pinned. Change either button under **Settings → Mouse**. Press **Esc**, drag back or drop on Cancel to stop. |
| Dismiss the capture card | The default is four seconds. Hover to pause, leave to restart, or click outside to dismiss. Choose 1–60 seconds, toggle outside clicks, or turn cards off under **Settings → Capture**. |
| Read text or a table | Press **Y** for text or **Shift+Y** for a table. Review before copying. **Shift+M** masks potentially sensitive lines. Check for missing masks and table errors before sharing. Recognition requires the relevant Windows OCR language. |
| Capture separate regions | Press **J** to keep the current region. Select another, then press **U** to join vertically or **Shift+U** horizontally. Only selected pixels are included. |
| Pick a color or scan a code | **C** copies the chosen color format. **Shift+C** copies RGB. **Q** reads a QR code offline and displays the result without opening it. |
| Manage pins | **Ctrl+Alt+V** pins clipboard content. Manage groups, locate pins, select multiple pins and save layouts in the pin manager. Shift-drag moves unlocked visible pins in the same group. |
| Compare or convert images | Select images in the basket and choose **Image tools**. Compare two images with a slider or a difference overlay. Create copies in PNG, JPEG or lossless WebP, combine images or export a PDF. Animated files export as a still frame. |
| Automate the rack | Right-click a rod to configure matching rules. Manual drops take precedence. Right-click an item to remove it after one use, after a delay or at midnight. Expiry only detaches the item. |
| Use a local utility | Click the toolbox on the default rod or open **Tools** in the sidebar. Right-click the toolbox for favorites. Press **Ctrl+K** to search and **Ctrl+Enter** to run. Drag the divider to resize the editors. Save or copy results before closing the window. |

![Local tools](docs/images/en-tools.png)

**Pulling a rod down to clear it can delete data.** App-owned screenshots go to the Recycle Bin and notes are removed. External files are detached and kept. Drag back before release to cancel. You can disable pull-to-clear for individual rods.

## Local data and updates

By default both builds use `%LOCALAPPDATA%\ClothesRack-Rust`. Uninstalling keeps this directory. Clipboard collection, Home content previews, persistent OCR indexing, daily snapshots and crash recovery for selections are opt-in. Presentation mode hides the rack and pins and pauses collection. Right-click the tray icon to exit.

For a separate portable profile, place an empty `ClothesRack.portable` file beside the standalone EXE, or start it with `--portable`. The application will use a writable `PortableData` folder beside the EXE.

For another PC, choose **Settings → Data → Transfer & preferences**. The preference-only file excludes history and paths. A full transfer folder contains unencrypted notes, settings, file references, locally managed images and pins. Keep it private. External files are referenced by path. Restore only your own trusted backups.

Update checks use GitHub over HTTPS and can be disabled. The program asks before downloading and installing. The executables are unsigned. Check the SHA-256 against the matching release file before running the installer.

```powershell
$file = 'ClothesRackSetup.exe'
$expected = (Get-Content -LiteralPath "$file.sha256" -Raw).Trim().Split(' ')[0]
if ((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -ne $expected) {
    throw 'Checksum mismatch'
}
```

## Build and license

Use PowerShell 7 and stable Rust for `x86_64-pc-windows-gnu`. Run `./build.ps1 -Verify` from the repository root to run the tests, build both EXEs and assemble the license notices. Find the binaries in `releases/`. The [contribution guide](CONTRIBUTING.md) includes the detailed steps in Chinese.

[MIT license](LICENSE) · [Credits and third-party notices](NOTICE) · [Security](SECURITY.md). The interface draws inspiration from [Tendedero](https://github.com/alejandrobujan/tendedero). ClothesRack is an independent Windows project.
