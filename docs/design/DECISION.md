# Design decision

**Chosen: Direction A, "Glass Calm"**, decided 2026-12-05.

Design canvas, with every screen and the Tweaks for OS, theme, glass and accent:
https://claude.ai/artifact/3MwJgzcFVQauouqKKzwxLn

The source of each screen is in [mockups/](mockups/). These are `.dc.html` design files, and they render on the canvas.

## What Direction A is

It mixes **Prism "Obsidian Glass"** (MIT) with **naimbh "Calm"**. Calm is GPL-3.0, so we take its ideas only and none of its code.

- **Layout:**
  - A glass sidebar and status bar float over an ambient glow.
  - The download list sits on a **solid** sheet.
- **From Calm:**
  - **Island pill:** "3 downloading · all done by 10:52".
  - **Speed:** a big gradient speed number with connection bars and a 60-second speed wave.
  - **Rows:** downloading rows fill as they progress, and files show paper-style icons with an extension band.
  - **Command bar** (Ctrl/⌘K) and a **drop sheet**.
  - Start now / Tonight / After current downloads.
- **From Prism:**
  - Glass is used only on chrome, never under data.
  - Status is shown as colour + icon + text.
  - Connection segments use spectrum colours.
  - A 4 px grid and tabular numbers.
- **Fonts:** Geist and Geist Mono. **Themes:** dark and light. **Accent:** user-chosen.
- **Glass materials:** Liquid (default), Frosted, and Solid. Solid kicks in automatically when the OS asks for reduced transparency, on software rendering, and over Remote Desktop.
- **Window controls follow the OS.** macOS shows traffic lights on the left. Windows shows min/max/close on the right. Linux shows GNOME-style round buttons. The rest of the UI is identical on all three.

## Screens covered

| Screen | Mockup |
|---|---|
| Main window on Windows, macOS and Linux, plus Solid | `Main`, `MainMac`, `MainLinux`, `MainSolid` |
| Progress window, IDM-style (Status / Connections / Speed limiter / On completion) | `Progress` |
| Browser capture dialog | `Capture` |
| Video download: detect, download, MP3, convert | `Video` |
| Settings › Appearance | `Settings` |
| Mini window, dropzone, tray menu, toast, video pill | `Desktop` |
| Command bar and drop sheet | `CommandBar` |
| One glass, three systems: the cross-OS spec | `Platforms` |

Direction B ("Pro Grid", an IDM-style dense table) was **not chosen**. Its mockup is kept for reference. Its denser row height could return later as a "Compact" density option inside Direction A.
