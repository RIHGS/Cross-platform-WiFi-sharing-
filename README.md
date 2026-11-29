# WiFi Sharing

Fast, local Wi-Fi sharing between a PC and phones - plus a Bluetooth Low Energy (BLE) scanner for pairing.

**WiFi Sharing** started as a BLE scanner and evolved into a complete local-network sharing loop:

1. **Scan & pair** nearby BLE devices (phones) from a Tauri desktop app.
2. **Share the PC's Wi-Fi** with a paired phone over the local network (QR code / password).
3. **Share the phone's Wi-Fi** (hotspot) to the PC - often in a single tap.

---

## Table of Contents

- [Overview](#overview)
- [Features](#features)
- [How It Works](#how-it-works)
- [Repository Structure](#repository-structure)
- [Prerequisites](#prerequisites)
- [Getting Started](#getting-started)
  - [BLE Scanner](#ble-scanner)
  - [HotspotLink Daemon](#hotshinklink-daemon)
- [Usage](#usage)
  - [Using the BLE Scanner](#using-the-ble-scanner)
  - [Sharing Wi-Fi with HotspotLink](#sharing-wifi-with-hotshinklink)
- [Configuration](#configuration)
- [Building from Source](#building-from-source)
- [Packaging](#packaging)
- [Platform Notes](#platform-notes)

---

## Overview

The repo contains two cooperating pieces:

| Piece | Path | Tech |
| --- | --- | --- |
| **BLE Scanner** | [`ble-scanner/`](./ble-scanner) | Tauri v2 desktop app (Rust backend via [btleplug](https://crates.io/crates/btleplug), TypeScript + Vite frontend) |
| **HotspotLink daemon** | [`hotspot-link/daemon/`](./hotspot-link/daemon) | Rust background daemon (axum IPC + HTTP server, CLI) that exposes a phone web UI and Wi-Fi sharing |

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
  - Viewing the PC's saved Wi-Fi networks (via Windows netsh export) with **QR code** / password / copy.
  - Sending the phone's own Wi-Fi (hotspot) credentials to the PC - **one-tap share**.
  - Unlinking the phone.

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
4. The phone can now:
   - Open the paired view and pick a saved network on the PC - scan the QR code to join, or copy the password.
   - Or enter its own hotspot SSID/password - **Send to PC** - the PC connects to the phone's network.
5. To undo the link, run `hotspotlinkd forget` on the PC (or use **Unlink** in the phone UI).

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
    packaging/                # install assets (Windows Task Scheduler, Linux systemd)
  package.json                  # Root convenience scripts for the Tauri app
  phase1plan.txt                # Original phase-1 planning notes
  README.md
```

## Prerequisites

- **OS:** Windows 10/11 (primary target - uses Windows Bluetooth and `netsh wlan` APIs).
- **Rust:** stable toolchain (`rustup`).
- **Node.js:** 18+ with npm (only needed for the BLE scanner frontend).
- **Tauri prerequisites:** WebView2 runtime (preinstalled on most Windows machines) + Tauri CLI v2.
- **Bluetooth:** a working Bluetooth adapter/radio; Bluetooth enabled in Windows.
- **Wi-Fi sharing:** requires the `netsh` CLI (Windows).

## Getting Started

### BLE Scanner

```bash
# from the repository root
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

**Typical phone to PC sharing flow:**

1. Start the daemon on the PC (it stays running in the background):

   ```bash
   cd hotspot-link/daemon
   cargo run
   ```

2. On the PC, start a pairing session:

   ```bash
   cargo run -- pair
   ```

   Output looks similar to:

   ```
   Pairing window open for 120s.
   PIN: 123456
   On your phone (connected to the same Wi-Fi), open: http://192.168.1.42:8787
   Enter this PIN on that page to link your phone.
   ```

3. On the phone, open the printed URL and enter the 6-digit PIN (with optional phone name).
4. Once linked, the phone shows the **Paired** view:
   - **This PC's Wi-Fi**: pick a saved network - show/copy password or scan QR to join.
   - **Send this phone's Wi-Fi to the PC**: enter the phone's hotspot SSID/password - **Send to PC** (or use the **Share to PC** quick-share button).
5. When finished, unlink:

   ```bash
   cargo run -- forget
   ```

   or use **Unlink this phone** in the phone UI.

## Configuration

The daemon reads environment variables (all optional):

| Variable | Default | Description |
| --- | --- | --- |
| `HOTSPOTLINK_IPC_ADDR` | `127.0.0.1:45678` | Address for the local IPC server. |
| `HOTSPOTLINK_HTTP_ADDR` | `0.0.0.0:8787` | Address for the phone web UI / API. `0.0.0.0` exposes it to the LAN. |
| `HOTSPOTLINK_CONFIG_DIR` | OS config dir `/hotspotlink` | Base directory for `config.json` (paired state). |

## Building from Source

```bash
# BLE Scanner (from repo root)
npm install
npm run dev        # or: npm run web / npm run build / npm run tauri build

# HotspotLink daemon
cd hotspot-link/daemon
cargo build --release
```

## Packaging

- **Windows:** run `hotspot-link/packaging/windows/install.ps1` to install the daemon as a hidden Task Scheduler task and open firewall port 8787. The release binary is expected at `hotspot-link/daemon/target/release/hotspotlinkd.exe` (fallback: packaged beside the script).
- **Linux:** use `hotspot-link/packaging/linux/hotspotlinkd.service` as a systemd user unit.

## Platform Notes

- **Windows** is the primary platform (Bluetooth + `netsh wlan` integration).
- **Linux/macOS:** BLE scanning support and Wi-Fi platform implementations are still partial; full feature parity is Windows-focused for now.

