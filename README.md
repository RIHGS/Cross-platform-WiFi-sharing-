# WiFi Sharing

Fast, local Wi-Fi sharing between a PC and phones - plus a Bluetooth Low Energy (BLE) scanner for pairing.

**WiFi Sharing** started as a BLE scanner and evolved into a complete local-network sharing loop:

1. **Scan & pair** nearby BLE devices (phones) from a Tauri desktop app.
2. **Share the PC's Wi-Fi** with a paired phone over the local network (QR code / password).
3. **Share the phone's Wi-Fi** (hotspot) to the PC by scanning the phone's Wi-Fi QR with the PC's browser camera (or entering it manually).

---

## Table of Contents

- [Overview](#overview)
- [Features](#features)
- [How It Works](#how-it-works)
- [Repository Structure](#repository-structure)
- [Prerequisites](#prerequisites)
- [Getting Started](#getting-started)
  - [BLE Scanner](#ble-scanner)
  - [HotspotLink Daemon](#hotspotlink-daemon)
  - [Mobile Shell](#mobile-shell)
- [Usage](#usage)
  - [Using the BLE Scanner](#using-the-ble-scanner)
  - [Sharing Wi-Fi with HotspotLink](#sharing-wifi-with-hotspotlink)
- [Configuration](#configuration)
- [Building from Source](#building-from-source)
- [Packaging](#packaging)
- [Platform Notes](#platform-notes)

---

## Overview

The repo contains three cooperating pieces:

| Piece | Path | Tech |
| --- | --- | --- |
| **BLE Scanner** | [`ble-scanner/`](./ble-scanner) | Tauri v2 desktop app (Rust backend via [btleplug](https://crates.io/crates/btleplug), TypeScript + Vite frontend) |
| **HotspotLink daemon** | [`hotspot-link/daemon/`](./hotspot-link/daemon) | Rust background daemon (axum IPC + HTTP server, CLI) that exposes a phone web UI and Wi-Fi sharing |
| **Mobile shell** | [`hotspot-link/mobile/`](./hotspot-link/mobile) | Capacitor 7 wrapper for the same phone UI, usable as an Android/iOS app |

The overall goal: **share a Wi-Fi network between a Windows PC and a phone without reconfiguring hotspots every time.**

## Features

### BLE Scanner (`ble-scanner/`)

- Live Bluetooth LE scanning with a real-time device list.
- Signal strength visualization (RSSI to signal bars).
- Device details: name, address, TX power, manufacturer data (with company names), service UUIDs, last-seen time.
- GATT-based **pair / unpair** of discovered devices.
- Automatic pruning of stale (unpaired) devices.

### Wi-Fi Sharing (`hotspot-link/`)

- `hotspotlinkd` background daemon exposing:
  - Local IPC server (loopback) for control commands.
  - LAN web server (phone UI) bound to all interfaces, port **8787** by default.
- Pairing via **6-digit PIN** (valid 120s, max 5 attempts).
  - Phone web UI for:
    - Viewing the PC's saved Wi-Fi networks (via Windows netsh export) with **QR code** / password / copy, after PC approval.
    - Sending the phone's own Wi-Fi (hotspot) credentials to the PC - **one-tap share**.
    - Unlinking the phone.
  - PC-side browser QR scan:
    - On the PC, scan a phone-generated **Wi-Fi QR** and let the daemon join that network.

## How It Works

1. The Rust daemon (`hotspotlinkd`) starts:
   - IPC listener on `127.0.0.1:45678`.
   - HTTP server on `0.0.0.0:8787` serving the phone UI + JSON APIs.
2. On the PC, run:

   ```bash
   hotspotlinkd pair
   ```

   The CLI prints a fresh **6-digit PIN** and the phone URL (`http://<PC-IP>:8787`).
3. The phone (same LAN) opens that URL, enters the PIN, and receives a bearer token to use for authorized API calls.
4. Before the phone can view saved PC network passwords, approve it on the PC: open `http://localhost:8787` and choose **Allow saved network access**. Approval lasts 15 minutes and the phone refreshes automatically.
5. The phone can now:
   - Open the paired view and pick a saved network on the PC - scan the QR code to join, or copy the password.
   - Or enter its own hotspot SSID/password - **Send to PC** - the PC connects to the phone's network.
6. For the phone-to-PC direction, the PC can either scan the phone's Wi-Fi QR or use the manual form.
7. To undo the link, run `hotspotlinkd forget` on the PC (or use **Unlink** in the phone UI).

BLE pairing (`ble-scanner`) is the complementary flow: scan - pair via GATT.

## Repository Structure

```
WIFI-SHARING/
  ble-scanner/                 # Tauri + Vite + TS BLE scanner desktop app
    src/                      # Frontend (main.ts, styles.css)
    src-tauri/                # Rust backend (scan.rs uses btleplug)
  hotspot-link/
    daemon/                   # Rust daemon (hotspotlinkd)
      src/                  # ipc.rs, web.rs, web_index.html, wifi.rs, pairing.rs, cli.rs, config.rs, state.rs
    mobile/                   # Capacitor shell for the phone UI (Android/iOS)
    packaging/                # install assets (Windows Task Scheduler, Linux systemd)
  package.json                  # Root convenience scripts for the Tauri app
  phase1plan.txt                # Original phase-1 planning notes
  README.md
```

## Prerequisites

- **OS:** Windows 10/11 (primary target - uses Windows Bluetooth and `netsh wlan` APIs).
- **Rust:** stable toolchain (`rustup`).
- **Node.js:** 18+ with npm (BLE scanner and mobile shell).
- **Tauri prerequisites:** WebView2 runtime (preinstalled on most Windows machines) + Tauri CLI v2.
- **Bluetooth:** a working Bluetooth adapter/radio; Bluetooth enabled in Windows.
- **Wi-Fi sharing:** requires the `netsh` CLI (Windows).

## Getting Started

### BLE Scanner

```bash
# from the repository root
npm --prefix ble-scanner install
npm run dev        # launches the Tauri desktop app in dev mode
npm run web        # launches plain Vite dev server (browser only)
```

Or inside `ble-scanner/`:

```bash
npm run tauri dev  # Tauri desktop app (dev)
npm run dev        # Vite dev server (browser only)
npm run build      # type-check + production build
npm run tauri build  # Tauri desktop production build
```

### HotspotLink Daemon

```bash
cd hotspot-link/daemon

cargo run              # runs the daemon in the foreground
cargo run -- status    # show daemon / pairing status
cargo run -- pair      # open pairing window + print PIN
cargo run -- forget    # unlink paired device
```

A release binary can be produced with:

```bash
cargo build --release
```

### Mobile Shell

The Capacitor shell packages the phone UI as an Android/iOS app and talks directly to the daemon over the LAN.

```bash
cd hotspot-link/mobile
npm install
npm run build          # copies public/ to dist/
npm run cap:sync       # builds and syncs web assets into the Android project
npx cap open android
```

The app asks for the PC address on first launch (for example `http://192.168.1.20:8787`) and stores it on the device. After pairing, approve saved-network access from `http://localhost:8787` on the PC. An Android project is included under `hotspot-link/mobile/android/`; it enables cleartext HTTP so the app can reach the local daemon. Building the APK still requires the Android SDK/Gradle. On macOS, add an iOS project with `npm run cap:add:ios`; iOS builds require an App Transport Security/local-network exception for the daemon's HTTP address.

## Usage

### Using the BLE Scanner

1. Launch the app (`npm run dev` from the root, or `npm run tauri dev` in `ble-scanner/`).
2. Make sure a Bluetooth adapter is available.
3. Click **Start Scan** - nearby BLE devices appear with signal bars and details.
4. Select a device and click **Pair**.
5. To remove a link, click **Unpair**.

Tips:

- Phones advertise in short bursts; keep the phone **screen on**.
- On Android, keep the phone on the same Wi-Fi/network and open *Settings - Connected devices*.
- On iPhone, just keep the screen on.
- If the phone was previously paired to this PC, Windows may hide it from scans - use **Pair** again to relink.

### Sharing Wi-Fi with HotspotLink

#### Phone hotspot to PC: scan the phone’s Wi-Fi QR (recommended)

1. Start the daemon on the PC (it stays running in the background):

   ```bash
   cd hotspot-link/daemon
   cargo run
   ```

2. Open the PC web UI in a browser:

   ```text
   http://localhost:8787
   ```

3. Start the PC camera, then on the phone show the Wi-Fi/hotspot QR. The PC scans it and joins that network automatically.

4. When the PC connects, finish with:

   ```bash
   cargo run -- forget
   ```

   or use **Unlink this phone** in the phone UI.

#### Phone hotspot to PC: manual entry

1. Start the daemon and pair the phone as described above.
2. On the phone, use **Send this phone's Wi-Fi to the PC** / **Share to PC** with the hotspot SSID/password.

#### Approve saved-network access

When a linked phone opens the paired view, the PC must approve access to saved network details. On the PC, open `http://localhost:8787`, find the linked-phone card, and choose **Allow saved network access**. Approval lasts 15 minutes; the phone retries automatically. Sending the phone's Wi-Fi to the PC does not require this approval.

#### PC to phone

1. Start the daemon and pair the phone.
2. On the phone, open the paired view and choose a saved PC network, scan its QR, or copy its password.

## Configuration

The daemon reads environment variables (all optional):

| Variable | Default | Description |
| --- | --- | --- |
| `HOTSPOTLINK_IPC_ADDR` | `127.0.0.1:45678` | Loopback address for the local IPC server; non-loopback addresses are rejected. |
| `HOTSPOTLINK_HTTP_ADDR` | `0.0.0.0:8787` | Address for the phone web UI / API. `0.0.0.0` exposes it to the LAN. |
| `HOTSPOTLINK_CONFIG_DIR` | OS config dir `/hotspotlink` | Base directory for `config.json` (paired state). |

The HTTP API allows cross-origin requests only from Capacitor webview origins (`capacitor://localhost`, `http://localhost`, and `https://localhost`) in addition to same-origin requests.

## Building from Source

```bash
# BLE Scanner (from repo root)
npm --prefix ble-scanner install
npm run dev        # or: npm run web / npm run build / npm run tauri build

# HotspotLink daemon
cd hotspot-link/daemon
cargo build --release

# Mobile shell web bundle
cd ../mobile
npm install
npm run build
```

## Packaging

- **Windows:** run `hotspot-link/packaging/windows/install.ps1` from an elevated PowerShell window to install the daemon as a hidden Task Scheduler task and open TCP port 8787 for Private/Domain networks. The release binary is expected at `hotspot-link/daemon/target/release/hotspotlinkd.exe` (fallback: packaged beside the script). The task launches a small VBS wrapper with `wscript.exe` so the daemon never shows a console window.
- **Windows zip:** run `hotspot-link/packaging/windows/build.ps1` to build a release binary and produce `dist/windows/HotspotLink-windows-release.zip` with `hotspotlinkd.exe`, `install.ps1`, and this README.
- **Linux:** use `hotspot-link/packaging/linux/hotspotlinkd.service` as a systemd user unit.

## Platform Notes

- **Windows** is the primary platform (Bluetooth + `netsh wlan` integration).
- **Linux/macOS:** BLE scanning support and Wi-Fi platform implementations are still partial; full feature parity is Windows-focused for now.
- **PC camera QR scanning** requires a secure browser context. Use `http://localhost:8787` on the PC, or serve the UI over HTTPS. Plain LAN HTTP can still use manual entry.
- **iPhone Personal Hotspot** does not expose a scannable Wi-Fi QR; enter its name and password manually.
- **Non-ASCII SSIDs** are handled as UTF-8; SSID names with leading/trailing spaces are preserved.
- **Native mobile builds** need the Android SDK/Gradle or Xcode. The Capacitor web bundle is built by `npm run build`; see [Mobile Shell](#mobile-shell).
- **PC-side approval:** linking is confirmed by the 6-digit PIN. Viewing saved PC network passwords additionally requires the PC owner to approve access from `http://localhost:8787`; approval lasts 15 minutes. Sending the phone's own hotspot credentials to the PC does not require approval.

