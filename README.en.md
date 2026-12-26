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

## Common tasks

| Task | How to do it |
| --- | --- |
| Preview a search result | In the 3.3 preview, hover over an image to see it beside the panel. Switch rows or leave to dismiss it. Use the taskbar to return to the main panel. |
| Manage history | Under **Settings → Data**, set image and note retention separately. You can require the list to exceed a count before removing old entries. Both rules default to off. Image files stay on disk. |
| Drag an item out | Left-drag to another app or Explorer. Right-drag to pin at the pointer. Files become path labels when pinned. Change either button under **Settings → Mouse**. Press **Esc**, drag back or drop on Cancel to stop. |
| Dismiss the capture card | The default is four seconds. Hover to pause, leave to restart, or click outside to dismiss. Choose 1–60 seconds, toggle outside clicks, or turn cards off under **Settings → Capture**. |
| Read text or a table | Press **Y** for text or **Shift+Y** for a table. Review before copying. **Shift+M** masks potentially sensitive lines. Check for missing masks and table errors before sharing. Recognition requires the relevant Windows OCR language. |
| Capture separate regions | Press **J** to keep the current region. Select another, then press **U** to join vertically or **Shift+U** horizontally. Only selected pixels are included. |
| Pick a color or scan a code | **C** copies the chosen color format. **Shift+C** copies RGB. **Q** reads a QR code offline and displays the result without opening it. |
| Manage pins | **Ctrl+Alt+V** pins clipboard content. Manage groups, locate pins, select multiple pins and save layouts in the pin manager. Shift-drag moves unlocked visible pins in the same group. |
| Compare or convert images | Select images in the basket and choose **Image tools**. Compare two images with a slider or a difference overlay. Create copies in PNG, JPEG or lossless WebP, combine images or export a PDF. Animated files export as a still frame. |
| Automate the rack | Right-click a rod to configure matching rules. Manual drops take precedence. Right-click an item to remove it after one use, after a delay or at midnight. Expiry only detaches the item. |
| Use a local utility | In 3.2, click the toolbox on the default rod or open **Tools** in the sidebar. Right-click the toolbox for favorites. Press **Ctrl+K** to search and **Ctrl+Enter** to run. Drag the divider to resize the editors. Save or copy results before closing the window. |

![Local tools](docs/images/en-tools.png)

**Pulling a rod down to clear it can delete data.** App-owned screenshots go to the Recycle Bin and notes are removed. External files are detached and kept. Drag back before release to cancel. You can disable pull-to-clear for individual rods.

## Local data and updates

Both builds use `%LOCALAPPDATA%\ClothesRack-Rust`. Uninstalling keeps this directory. Clipboard collection, Home content previews, persistent OCR indexing, daily snapshots and crash recovery for selections are opt-in. Presentation mode hides the rack and pins and pauses collection. Right-click the tray icon to exit.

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
