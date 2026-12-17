<div align="center">

<img src="assests/EasyShell.jpeg" alt="EasyShell — Hardware-Accelerated Liquid Glass Shell, Menu Bar & EasyStats for Windows" width="100%" />

<br />

<img src="assests/EasyShell_logo.png" alt="EasyShell Logo" width="96" />

# EasyShell

**Reclaim your Windows desktop. Replace the cluttered bottom taskbar with a liquid-glass Edge Panel, a Dynamic-Island Top Pill or full-width macOS Menu Bar, EasyStats Menus, EasyBattery (Lenovo Bypass & 40°C Heat Guard), EasyAwake, and EasyShell Hub — built natively in Rust.**

[![Latest Release](https://img.shields.io/github/v/release/Ummad-mk/EasyDock?style=for-the-badge&color=0078D4&label=Release)](https://github.com/Ummad-mk/EasyDock/releases/latest)
[![Built with Rust](https://img.shields.io/badge/Built%20with-Rust-orange?style=for-the-badge&logo=rust)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20x64-0078D4?style=for-the-badge&logo=windows)](https://github.com/Ummad-mk/EasyDock/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-2ea44f?style=for-the-badge)](Cargo.toml)

<p>
  <a href="https://github.com/Ummad-mk/EasyDock/releases/latest"><strong>Download Latest Release (v2.6.0)</strong></a>
  &nbsp;&bull;&nbsp;
  <a href="#live-demos">Watch Live Demos</a>
  &nbsp;&bull;&nbsp;
  <a href="#visual-tour">Visual Tour</a>
  &nbsp;&bull;&nbsp;
  <a href="#why-easyshell">Why EasyShell?</a>
  &nbsp;&bull;&nbsp;
  <a href="#building-from-source">Build from Source</a>
</p>

</div>

---

## Why EasyShell?

The default Windows taskbar stays locked across the bottom of every screen, eats up vertical workspace, buries system toggles inside separate menus, and offers little visual adaptation to your wallpaper or open apps. **EasyShell** reimagines Windows desktop navigation from first principles using **GPUI**, **Direct3D 11**, and **DirectComposition**:

| Everyday Windows Friction | How EasyShell Makes It Effortless |
| --- | --- |
| **Static bottom bar steals vertical screen space** | **Edge Panel + Top Pill / EasyBar mode** hides chrome into a customizable **Edge Handle** (1–24 px, visible or invisible) on the Left/Right border, paired with either an **Adaptive Top-Center Capsule** or a sharp, edge-to-edge **EasyBar** that cleanly reserves top screen space (`ABE_TOP`). |
| **Hunting through scattered Start, Search, Tray & Quick Settings** | Use **EasyBar** or hover the **Unified Top-Center Dynamic Island** to reveal **Start**, **Search**, expandable **System Tray (`^`)**, **EasyAwake**, **EasyStats Menus**, **EasyBattery**, **Security**, **Wi-Fi**, **Volume**, **Battery %**, **Clock**, and **Notifications**. |
| **Clunky window switching & zero per-app feedback** | Hover any running app in the **Edge Panel** for crisp live window thumbnails, drag icons cleanly to reorder pins, or scroll the mouse wheel directly over **Volume** or an app icon to adjust audio levels on the fly. |
| **Unreadable glass over dark vs. bright apps** | **Adaptive Backdrop Tone** samples real-time luminance behind every island via Desktop Duplication shaders and smoothly shifts light/dark foreground contrast automatically, while **EasyBar** supports its own independent theme (solid by default for zero overhead). |
| **Native taskbar fighting alongside overlays** | EasyShell's out-of-process `easydock-shellguard.exe` suppresses the native Windows taskbar cleanly while running and restores every monitor's taskbar, work area, and auto-hide state when you exit — plus a one-click **Restore Windows Taskbar** button in Hub. |
| **Config files and app restarts to tweak look & feel** | Launch **EasyShell Hub (`EasyShellHub.exe`)** with a live **Quick Control Strip**, instant search, **Help & Guide** tab, and real-time switching between **Liquid Glass**, **Translucent**, **Acrylic**, and **Solid** with zero restarts. |

---

## Live Demos

See **EasyShell** in motion — powered by velocity-preserving critically damped Apple HIG springs across every hover glide, expansion, and flyout transition.

<table>
  <tr>
    <td width="35%" align="center" valign="top">
      <strong>Android-Inspired Apps Edge Panel</strong><br /><br />
      <img src="assests/videos/Screen%20Recording%202026-12-16%20014411.gif" alt="EasyDock Edge Panel hover demo" /><br /><br />
      <sub>Slim high-contrast Edge Handle glides smoothly into the full Apps Edge Panel on hover and collapses cleanly out of the way.</sub>
    </td>
    <td width="65%" align="center" valign="top">
      <strong>Unified Dynamic-Island Pill &amp; Liquid Glass Flyouts</strong><br /><br />
      <img src="assests/videos/Screen%20Recording%202026-12-16%20014449.gif" alt="EasyDock full desktop workflow demo" /><br /><br />
      <sub>Seamless transition between idle Top Pill, expanded Search + System Tools, Edge Panel magnification, and refractive flyout panels.</sub>
    </td>
  </tr>
</table>

---

## Visual Tour

### 1. Unified Top-Center Dynamic-Island Pill
Compact and distraction-free at rest with a crisp **double-line capsule bevel** and live clock — expanding smoothly on hover to surface every system tool.

<table>
  <tr>
    <td width="35%" align="center" valign="middle">
      <strong>Unhovered Idle Pill</strong><br /><br />
      <img src="assests/screenshots/Screenshot%202026-12-16%20013747.gif" alt="Unhovered idle Top-Center Pill showing live time" /><br /><br />
      <sub>Subtle concentric double-line edge rim with compact clock and optional unread badge indicator.</sub>
    </td>
    <td width="65%" align="center" valign="middle">
      <strong>Expanded Pill on Hover</strong><br /><br />
      <img src="assests/screenshots/Screenshot%202026-12-16%20013751.gif" alt="Expanded Top-Center Pill with Start, Search, Tray, Quick Status, Clock, and Notifications" /><br /><br />
      <sub>Full access to Start, Search, Tray Overflow (<code>^</code>), Security, Wi-Fi, Volume, Battery %, Clock, and Notifications.</sub>
    </td>
  </tr>
</table>

### 2. Apps Edge Panel & Integrated Liquid Glass Flyouts
Every system flyout anchors right below the Top Pill or beside the Edge Panel with matching refractive **Liquid Glass**, **Translucent**, or frosted **Acrylic** shaders.

<table>
  <tr>
    <td width="28%" align="center" valign="top">
      <strong>Apps Edge Panel &amp; Previews</strong><br /><br />
      <img src="assests/screenshots/Screenshot%202026-12-16%20013735.gif" alt="Apps Edge Panel with live window hover preview thumbnail" /><br /><br />
      <sub>Live thumbnail previews, active running indicators, Recycle Bin &amp; Downloads shortcuts.</sub>
    </td>
    <td width="36%" align="center" valign="top">
      <strong>Start &amp; Unified Search</strong><br /><br />
      <img src="assests/screenshots/Screenshot%202026-12-16%20013757.gif" alt="EasyDock Start & Search Liquid Glass flyout" /><br /><br />
      <sub>Instant app &amp; file search, pinned grid, recent items, and quick power / Hub shortcuts.</sub>
    </td>
    <td width="36%" align="center" valign="top">
      <strong>Control Centre</strong><br /><br />
      <img src="assests/screenshots/Screenshot%202026-12-16%20013803.gif" alt="EasyDock Control Centre flyout with Wi-Fi, Bluetooth, Battery, Audio, and Brightness" /><br /><br />
      <sub>One-click Wi-Fi 6, Bluetooth 5.2, Ethernet, Battery stats, live Audio &amp; Brightness sliders, and Night Light / Focus toggles.</sub>
    </td>
  </tr>
  <tr>
    <td align="center" valign="top">
      <strong>Calendar &amp; Clock</strong><br /><br />
      <img src="assests/screenshots/Screenshot%202026-12-16%20013807.gif" alt="EasyDock Calendar flyout" /><br /><br />
      <sub>Interactive month navigator with accent-highlighted today marker and live digital readout.</sub>
    </td>
    <td colspan="2" align="center" valign="top">
      <strong>Notification Centre</strong><br /><br />
      <img src="assests/screenshots/Screenshot%202026-12-16%20013814.gif" alt="EasyDock Notification Centre flyout" height="420" /><br /><br />
      <sub>Grouped Windows app notifications with per-app icons, timestamps, and one-click clear actions.</sub>
    </td>
  </tr>
</table>

### 3. EasyStats Menus, EasyBattery & EasyAwake
Built-in native Win32 telemetry (zero external crates, zero admin required) with **iStat Menus**-style CPU/Memory/Sensors views, **AlDente**-style **EasyBattery** (direct Lenovo `\\.\EnergyDrv` Bypass/Conservation Mode, Top Up force charging, 40°C Heat Guard, and curved Sankey power-flow ribbons), and one-click **EasyAwake**.

<table>
  <tr>
    <td width="33%" align="center" valign="top">
      <strong>EasyStats Menus — CPU &amp; GPU</strong><br /><br />
      <img src="assests/screenshots/Screenshot%202026-12-17%20223335.png" alt="EasyStats Menus CPU and GPU view" /><br /><br />
      <sub>Live User/System history chart, per-core load rings, Top 5 CPU processes, 4 GPU/Disk rings, Load average, and Uptime.</sub>
    </td>
    <td width="33%" align="center" valign="top">
      <strong>EasyStats Menus — Memory</strong><br /><br />
      <img src="assests/screenshots/Screenshot%202026-12-17%20223329.png" alt="EasyStats Menus Memory view" /><br /><br />
      <sub>Memory Pressure &amp; multi-segment RAM rings (App, Wired Kernel, Cached, Free), Top 5 RAM processes, Swap/Pagefile, and Disk C:.</sub>
    </td>
    <td width="33%" align="center" valign="top">
      <strong>EasyStats Menus — Sensors</strong><br /><br />
      <img src="assests/screenshots/Screenshot%202026-12-17%20223323.png" alt="EasyStats Menus Sensors view" /><br /><br />
      <sub>CPU &amp; GPU thermal rings, live ACPI &amp; battery temperature zones, Power (W), Voltage (V), Current (A), and CPU frequencies.</sub>
    </td>
  </tr>
  <tr>
    <td width="33%" align="center" valign="top">
      <strong>EasyBattery — Bypass &amp; 40°C Heat Guard</strong><br /><br />
      <img src="assests/screenshots/Screenshot%202026-12-17%20223301.png" alt="EasyBattery Bypass Mode and 40C Heat Guard" /><br /><br />
      <sub>Direct Lenovo Conservation / Bypass Mode (80% cap) without Lenovo Vantage, plus automatic 40°C Heat Protection that pauses charging when hot.</sub>
    </td>
    <td width="33%" align="center" valign="top">
      <strong>EasyBattery — Top Up Force Charging</strong><br /><br />
      <img src="assests/screenshots/Screenshot%202026-12-17%20223315.png" alt="EasyBattery Top Up Force Charging" /><br /><br />
      <sub>One-click <strong>Top Up</strong> disables Bypass and forces charging to 100% (overriding 40°C Heat Guard) with live wattage readout.</sub>
    </td>
    <td width="33%" align="center" valign="top">
      <strong>EasyBattery — Curved Sankey Power Flow</strong><br /><br />
      <img src="assests/screenshots/Screenshot%202026-12-17%20223355.png" alt="EasyBattery expanded Sankey power flow" /><br /><br />
      <sub>Click the Laptop tile (<code>3</code> badge) to expand curved glass Sankey ribbons splitting power across CPU, Display/GPU, and Other.</sub>
    </td>
  </tr>
  <tr>
    <td width="33%" align="center" valign="top">
      <strong>EasyBattery — Live Discharge Sankey Flow (Liquid Glass)</strong><br /><br />
      <img src="assests/screenshots/Pasted%20image%202026-12-18%20002213.png" alt="EasyBattery Liquid Glass live discharging Sankey power flow showing 7.2 W split across CPU, Display/GPU, and Other" /><br /><br />
      <sub>Live battery discharge (<code>7.2 W</code>) with real-time curved Sankey ribbons splitting draw across <strong>CPU</strong> (<code>1.5 W</code>), <strong>Display/GPU</strong> (<code>1.00 W</code>), and <strong>Other</strong> (<code>4.6 W</code>), interactive right-side quick-jump tiles, and <em>Using Significant Energy</em> apps.</sub>
    </td>
    <td width="33%" align="center" valign="top">
      <strong>EasyBattery — Details Drawer &amp; EasyAwake Controls</strong><br /><br />
      <img src="assests/screenshots/Screenshot%202026-12-17%20223438.png" alt="EasyBattery details drawer with Health, Cycles, Capacity, Heat Guard, and EasyAwake" /><br /><br />
      <sub>Click the Battery capsule or top-right Grid icon to inspect Battery Health ring, Cycle Count, Capacity (Wh), Voltage (V), real-sensor 40°C Heat Guard, and EasyAwake switch.</sub>
    </td>
    <td width="33%" align="center" valign="middle">
      <strong>EasyAwake (Keep Screen Awake)</strong><br /><br />
      <img src="assests/screenshots/Screenshot%202026-12-17%20223402.png" alt="EasyAwake glowing amber Coffee button" width="96" /><br /><br />
      <sub>Dedicated amber-lit Coffee icon on the Top Pill &amp; EasyBar to prevent Windows display sleep with a single click.</sub>
    </td>
  </tr>
</table>

---

## Core Capabilities

- **Modular Native Executables — `EasyShell.exe`, `EasyShellHub.exe` & `easydock-shellguard.exe`**
  - **`EasyShell.exe`**: Ultra-low-overhead overlay host rendering the Edge Panel, Classic Dock, Dynamic-Island Top Pill, edge-to-edge **EasyBar**, **EasyStats Menus**, **EasyBattery**, live thumbnails, and custom flyouts.
  - **`EasyShellHub.exe`**: Redesigned companion control hub with a top **Quick Control Strip**, instant search, **Help & Guide** tab, live `settings.toml` synchronization, **Launch / Restart EasyShell**, and **Restore Windows Taskbar** recovery.
  - **`easydock-shellguard.exe`**: Out-of-process taskbar & work-area guard (`--restore-taskbar` emergency CLI supported).

- **Real-Time Materials & Independent EasyBar Theming**
  - Switch **Dock, Edge Panel, Top Pill, Flyouts, and EasyShell Hub** between **Liquid Glass**, **Translucent**, **Acrylic**, and **Solid** with customizable surface opacity (`15%–85%`), corner roundness (`0–32 px`), and light/dark/OLED themes — plus an independent **EasyBar Theme** selector and **°C / °F** temperature unit toggle.

- **Power-User Interactions & Shortcuts**
  - **Edge Handle Customization**: Dock on Left or Right edge; tune handle width (`1–24 px`, default `4 px`, visible or invisible), height (`60–900 px`), vertical placement (`10%–90%`), and hover delays.
  - **Mouse-Wheel Audio**: Scroll directly over the Volume button for system volume, or over any app icon to tune that app's individual mixer volume.
  - **Quick Menus**: Right-click anywhere on the Top Pill / EasyBar, Edge Handle, or Start logo (`Win+X` replacement) for instant **EasyShell Hub** and shell controls; `Shift + Right-click` opens the full island context menu.
  - **Keyboard Launchers**: Press `Win + 1..9` to launch, focus, or minimize dock apps directly; launch the Hub anytime via `EasyShell.exe --hub` or `EasyShell.exe --settings`.

---

## Quick Start (Pre-Built Release)

1. Download **`EasyShell-v2.6.0-win-x64.zip`** (or `EasyShell.exe`, `EasyShellHub.exe`, and `easydock-shellguard.exe`) from the [**GitHub Releases**](https://github.com/Ummad-mk/EasyDock/releases/latest) page.
2. Keep **`EasyShell.exe`**, **`EasyShellHub.exe`**, and **`easydock-shellguard.exe`** in the same folder.
3. Run **`EasyShell.exe`** to launch EasyShell (or open **`EasyShellHub.exe`** first to customize your layout, EasyBar theme, Edge Handle sizing, and Windows Startup autostart).

---

## Architecture

| Crate | Responsibility |
| --- | --- |
| `crates/easydock` | `EasyDock.exe` & `EasyDockHub.exe` entrypoints, dock islands, Adaptive Double-Line Top Pill, Edge Panel, flyouts, themes, tray/sysstate, and Hub UI |
| `crates/rf-glass` | Custom DirectComposition + Desktop Duplication HLSL refractive Liquid Glass, frosted Acrylic blur, and Translucent shader engine |
| `crates/rf-win` | Windows shell integration, dock spring & layout geometry, taskbar suppression, audio mixer, and media/system state bridges |
| `crates/rf-shellguard` | Self-hosted taskbar strip guard (`tbwork`) and safe multi-monitor work-area restoration |
| `crates/rf-core` | Core low-level Windows & imaging utilities shared across workspace crates |

---

## Building from Source

### Prerequisites
- Windows 10 or Windows 11 (x64)
- [Rust toolchain](https://rustup.rs/) (Edition 2024) with MSVC build tools (`x86_64-pc-windows-msvc`)

### Build Release Executables
```powershell
cargo build --release --bin EasyDock --bin EasyDockHub
```
Outputs:
```text
target/release/EasyDock.exe
target/release/EasyDockHub.exe
```

### Run Unit Tests
```powershell
cargo test -p rf-shellguard tbwork::
cargo test -p rf-win --lib dock::layout::
cargo test -p rf-win --lib dock::panel::
cargo test -p rf-win --lib dock::magnify::
cargo test -p rf-win --lib dock::spring::
```

---

## License

MIT
