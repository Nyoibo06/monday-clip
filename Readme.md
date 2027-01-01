<div align="center">
<img width="200" height="200" alt="90b102b5-5d7f-465a-968f-0663bb94e0cb" src="https://github.com/user-attachments/assets/07734966-d64b-4c48-b1a1-abfcd59ffcc3" />

# Monday.Clip

A small game clipper for Windows. Play first, save the moment after it happens.

[Download the latest release](https://github.com/Nyoibo06/monday-clip/releases/latest)

</div>

---

## About

Monday.Clip sits in the system tray and keeps the last stretch of your gameplay ready. When something worth keeping happens, press the hotkey and it is saved as an MP4.

It is a single program of about 5 MB, written in Rust. There is nothing to install and no account to create.

## Preview

<div align="center">

<img width="716" height="418" alt="ui prev 1" src="https://github.com/user-attachments/assets/64f702ca-d43b-49a3-8244-ec8e91c6fc1d" />

<br><br>

<img width="716" height="418" alt="ui prev 2" src="https://github.com/user-attachments/assets/25da9ff5-a667-4d2a-9835-40878ed0fdfc" />


</div>

## What it does

**Recording**

- Saves the last 30 seconds, 1 minute, 5 minutes or 10 minutes
- Uses your graphics card's hardware encoder (H.264 or HEVC)
- Records up to your screen resolution, at 30, 60 or 120 FPS
- Captures all PC sound or the game only, with an optional microphone
- Can stay asleep until a game is running

**Your clips**

- Sorted into one folder per game
- Search, filter, rename and delete from inside the app
- Trim without re-encoding, so there is no quality loss
- Make a smaller copy that fits Discord's 20 MB limit, ready to paste
- Upload to YouTube as private, unlisted or public, by hand or after you close the game

## Why Monday.Clip

Many clipping tools come bundled with a platform: a sign-in, a feed, a launcher. Monday.Clip only records, organizes and shares.

| | |
| --- | --- |
| **Small** | One executable, no installer |
| **Yours** | Clips are plain MP4 files in a folder you choose |
| **Private** | Nothing is uploaded unless you connect YouTube and ask for it |
| **Easy on memory** | The replay buffer is kept on disk, not in RAM |
| **Quiet** | Works from the tray while the window is closed |

## Getting started

1. Download `Monday.Clip.exe` from the [releases page](https://github.com/Nyoibo06/monday-clip/releases/latest).
2. Put it in a folder you plan to keep it in, then open it.
3. Choose your settings and start recording.
4. Press the hotkey in game. The default is `F8`, and you can change it in Settings.

Clips are saved to `Videos\Clips` unless you pick another folder.

The executable is not code-signed, so Windows SmartScreen may warn you the first time. Download it only from this repository.

## Requirements

- Windows 10 (version 2004 or newer) or Windows 11
- A graphics card with a hardware video encoder (NVIDIA, AMD or Intel)

## Updates

The app checks this repository for new releases. Updating takes one click, and the download is verified against its SHA-256 hash before it replaces the old version.

## Feedback

Found a problem? In the app, open **Settings > App > Copy error report**, then paste it into a new [issue](https://github.com/Nyoibo06/monday-clip/issues).

---

<div align="center">

Made by Glegol

</div>
