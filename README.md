<p align="center">
  <img src="assets/brand/banner.png" alt="Clickr — a tiny, precise auto clicker for Windows" width="100%">
</p>

<p align="center">
  <a href="https://github.com/EvanPluchart/clickr/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/EvanPluchart/clickr?color=7C6CFF&label=release"></a>
  <a href="https://github.com/EvanPluchart/clickr/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/EvanPluchart/clickr/ci.yml?branch=main&label=build"></a>
  <img alt="Windows 10/11" src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-4F8BFF">
  <img alt="Rust" src="https://img.shields.io/badge/made%20with-Rust%20%2B%20GPUI-E9EBF1">
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-8B91A1"></a>
</p>

**Clickr** is a modern alternative to the classic auto clickers, built for games such as Roblox where you need to click
fast, for a long time, without babysitting your mouse. It is a single portable `.exe`: no installer, no background
service, no ads. It sleeps at 0 % CPU when idle and keeps a drift-free rhythm when it clicks.

<p align="center">
  <img src="assets/screenshots/main.png" alt="Clickr main window" width="300">
  &nbsp;&nbsp;
  <img src="assets/screenshots/fixed-position.png" alt="Clickr with a fixed position and a click count" width="300">
</p>

## Download

1. Grab **`Clickr.exe`** from the [latest release](https://github.com/EvanPluchart/clickr/releases/latest).
2. Put it anywhere (Desktop, a USB stick…) and double-click it. That's it — it's fully portable.

> [!NOTE]
> The executable is not code-signed, so Windows SmartScreen may warn you the first time.
> Click **More info → Run anyway**. Every release is built from this repository by
> [GitHub Actions](.github/workflows/release.yml) and ships with a SHA-256 checksum.

Settings are saved automatically to `%APPDATA%\Clickr\config.json`. Delete that file to reset everything.

## Features

- **Global hotkey** — press <kbd>F6</kbd> anywhere, even in-game, to start or stop. Click the key badge to pick another one.
- **Millisecond precision** — hours / minutes / seconds / ms, quick presets, and a live clicks-per-second estimate.
- **Humanised timing** — optional random variation (± ms) so the rhythm isn't perfectly robotic.
- **Any button** — left, right or middle; single or double click.
- **Repeat** — until you stop it, or an exact number of clicks.
- **Fixed position** — hit *Choisir*, then click anywhere on screen to capture the point. That click is swallowed, so it
  never reaches your game. <kbd>Esc</kbd> cancels.
- **Safe start** — starting from the button gives you a 3-second countdown to move your mouse onto the game window.
- **Live stats** — clicks done, real clicks per second and elapsed time while it runs.
- **Responsive UI** — resize the window freely; settings switch to two columns when there is room.

> [!TIP]
> Number fields work like you'd expect: click and type (AZERTY top row or numpad), use the mouse wheel or <kbd>↑</kbd>
> <kbd>↓</kbd> to nudge, <kbd>Tab</kbd> to move to the next field, <kbd>Enter</kbd> to confirm.

The interface is currently in French.

<p align="center">
  <img src="assets/screenshots/wide.png" alt="Clickr in a wide window, two-column layout" width="680">
</p>

## Light by design

Measured on Windows 11 with the release build:

| | Clickr |
|---|---|
| CPU while idle | ~0 % (the UI only redraws when something changes) |
| CPU while clicking at 10 clicks/s | < 0.1 % |
| Memory (private) | ~40–70 MB, most of it GPUI's GPU renderer and fonts |
| Download | one ~8 MB executable, no runtime to install |

How the timing stays accurate:

- Clicks run on a dedicated thread that waits on a **high-resolution Windows waitable timer**
  (`CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`) instead of `sleep()` or a busy loop.
- Every click is scheduled against an **absolute deadline**, so small delays never add up over a long session. If the PC
  stalls, Clickr re-syncs instead of firing a burst of catch-up clicks.
- Inputs are sent with `SendInput`, prepared once per session, with zero allocation per click.
- The hotkey uses `RegisterHotKey` — no global keyboard hook, nothing watches your keystrokes. A low-level mouse hook
  exists only during the few seconds you are picking a position.

## Build from source

Requirements: [Rust](https://rustup.rs) (stable) and the
[Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with the *Desktop development
with C++* workload (MSVC + Windows SDK).

```powershell
git clone https://github.com/EvanPluchart/clickr
cd clickr
cargo build --release
```

The executable ends up in `target\release\clickr.exe`.

| Path | What lives there |
|---|---|
| `src/engine.rs` | Click thread: timer, deadlines, `SendInput` |
| `src/system.rs` | Global hotkey, on-screen position picker, key names |
| `src/ui.rs` | GPUI interface |
| `src/config.rs` | Settings and JSON persistence |
| `assets/brand/` | Logo, app icon (`.svg`, `.ico`) and banner |

### Releasing

Bump `version` in `Cargo.toml`, then push a matching tag:

```powershell
git tag v0.2.0
git push origin v0.2.0
```

The [release workflow](.github/workflows/release.yml) builds `Clickr.exe` on Windows, computes its checksum and
publishes a GitHub release with notes generated from the commits.

## Brand

The mark is a click point sending out two ripples that form a **C**. Files are in [`assets/brand`](assets/brand):

| File | Use |
|---|---|
| `clickr-icon.svg` / `clickr.ico` | App icon (gradient tile) |
| `clickr-mark.svg` | Symbol in brand violet |
| `clickr-mark-black.svg`, `clickr-mark-white.svg` | One-colour versions |
| `clickr-mark-small.svg` | Simplified cut for 16–32 px |

Colours: violet `#7C6CFF`, blue `#4F8BFF`, ink `#0D0E12`.

## Fair use

Auto clickers are tolerated in many games but not all of them. Check the rules of the game you play: you are responsible
for how you use Clickr. This project is not affiliated with Roblox Corporation.

## License

[MIT](LICENSE) © Evan Pluchart
