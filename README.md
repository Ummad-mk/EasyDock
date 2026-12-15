<div align="center">

<img src="assests/header.png" alt="EasyDock — Modern Dock for Windows built in Rust" width="100%" />

<br />

<img src="assests/EasyDock.png" alt="EasyDock Logo" width="88" />

# EasyDock

**A hardware-accelerated, liquid-glass Windows dock, Edge Panel, and Dynamic-Island Top Pill built in Rust.**

[![Built with Rust](https://img.shields.io/badge/Built%20with-Rust-orange?style=for-the-badge&logo=rust)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011-0078D4?style=for-the-badge&logo=windows)](https://github.com/Ummad-mk/cool-dock)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue?style=for-the-badge)](LICENSE)

</div>

---

## Overview

**EasyDock** ships two native executables (`EasyDock.exe` and the companion **EasyDock Hub** `EasyDockHub.exe`) powered by **GPUI**, **Direct3D 11**, and **DirectComposition**. It combines floating refractive glass islands, an Android-inspired **Apps Edge Panel**, a **Unified Top-Center Dynamic-Island Pill**, and the dedicated **EasyDock Hub** desktop settings experience.

---

## Key Features

- **Unified Dynamic-Island Top Pill**
  - Compact top-center capsule displaying time and notification badge when idle.
  - Smoothly expands on hover to reveal **Start**, **Search**, **System Tray**, **Wi-Fi / Volume / Battery** quick controls, **Clock**, and **Notifications**.
  - Matches the live refractive **Liquid Glass** or **Acrylic** theme across both unhovered and hovered states.

- **Android-Inspired Apps Edge Panel**
  - High-contrast **Edge Handle** dockable on either the **Left** or **Right** monitor edge with configurable handle width, height, vertical position, and hover timings.
  - Glides open smoothly on hover with responsive icon magnification, live hover window previews, Recycle Bin & Downloads shortcuts, and drag-to-reorder pinning.

- **Themes & Real-Time Materials**
  - **System / Light / Dark / Black (OLED)** palettes.
  - **Translucent** theme with customizable surface tint opacity (`15%–85%`).
  - **Acrylic** theme applying frosted blur and subtle micro-grain across the dock, Edge Panel, Top Pill, and flyout panels.
  - Adaptive backdrop tone automatically adjusts light/dark ink contrast based on what sits behind each island.

- **Built-In System Flyouts & Taskbar Integration**
  - Custom **Start & Search**, **Control Centre** (Wi-Fi, Bluetooth, Ethernet, Battery, Audio output devices, Brightness & Quick Toggles), **Calendar**, and **Notification Centre**.
  - Self-hosted taskbar guard (`--beside-guard`) hides the native Windows taskbar cleanly while active and restores work areas reliably on exit.

- **EasyDock Hub (`EasyDockHub.exe`)**
  - Dedicated desktop control & settings hub with live TOML synchronization (`settings.toml`) and one-click dock launch/restart:
    - Launch **`EasyDockHub.exe`** directly
    - **Right-click** anywhere on the **Top Pill** (idle or expanded) or **Edge Panel / Edge Handle** → **EasyDock Hub**
    - **Right-click** the **Start** logo (`Win+X` menu) → **EasyDock Hub**
    - Click the sliders icon in the **Start** menu footer
    - Launch via CLI: `EasyDock.exe --hub` or `EasyDock.exe --settings`

---

## Architecture

| Crate | Responsibility |
| --- | --- |
| `crates/cool-dock` | Main `EasyDock.exe` UI, dock islands, flyouts, themes, tray/sysstate, and integrated Settings window |
| `crates/rf-glass` | Custom DirectComposition + Desktop Duplication HLSL refractive Liquid Glass & Acrylic engine |
| `crates/rf-win` | Windows shell interop, dock geometry & spring layout math, taskbar hiding, and media/system bridges |
| `crates/rf-shellguard` | Taskbar strip guard (`tbwork`) and safe work-area restoration |
| `crates/rf-core` | Core low-level helpers shared across workspace crates |

---

## Building from Source

### Prerequisites
- Windows 10 or Windows 11 (x64)
- [Rust toolchain](https://rustup.rs/) (Edition 2024) with MSVC build tools (`x86_64-pc-windows-msvc`)

### Build Release Executables
```powershell
cargo build --release --bin EasyDock --bin EasyDockHub
```
The compiled executables are output to:
```text
target/release/EasyDock.exe
target/release/EasyDockHub.exe
```

### Run Unit Tests
```powershell
cargo test -p rf-shellguard tbwork::
cargo test -p rf-win dock::layout::
cargo test -p rf-win dock::panel::
```

---

## License

MIT
