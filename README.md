<div align="center">

<img src="assets/icon.png" width="112" alt="Tune Cache logo">

# Tune Cache

**RAM as a read cache for your drives – without a driver.**<br>
Learns which data is read from your drives most often and keeps it in memory, also after a reboot.

![Windows 10/11](https://img.shields.io/badge/Windows-10%20%7C%2011-0a2a52?style=for-the-badge&logo=windows)
![Rust](https://img.shields.io/badge/built%20with-Rust-0a2a52?style=for-the-badge&logo=rust)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-0a2a52?style=for-the-badge)](LICENSE)

<img src="docs/screenshots/tunecache.png" width="820" alt="Tune Cache window">

**[Polski opis: README.pl.md](README.pl.md)**

</div>

---

Tune Cache does what the RAM read cache in PrimoCache does: data that is often read from a drive is kept in RAM, so programs get it from memory instead of the drive. It works for every program, not only games. It is a sibling of [Tune Center](https://github.com/Atimaniac/tune-center) and looks the same.

> **Status: first release (1.0.0).** It builds for Windows and its logic is covered by tests, but it has not yet been checked on many computers. After the first start, see whether *Read tracking* shows "on" and whether *Last refresh* reports several GB/s.

## How it works

1. **Learning** (administrator) – the program watches which parts of files are read from the chosen drives using Windows ETW (the Microsoft-Windows-Kernel-File provider). Observation only: nothing is injected into other programs. It stores the file path and the numbers of 1 MB fragments, never the contents.
2. **Choosing** – every fragment has a score. It grows by 1 for each 10 minutes of use in which the fragment was read and halves after about 83 hours of computer use without a read. The highest scores go into memory, up to the limit (a quarter of RAM by default).
3. **Keeping in memory** – the chosen fragments are read with an ordinary file read, so Windows keeps them in its cache. Every few minutes (5 by default) they are read again; this takes a moment because the data is already in memory, and it keeps Windows from dropping it as long unused.
4. **After a reboot** – the learned data is saved in `tunecache-state.json`. With *Start with Windows* it is loaded back into memory a minute after the system starts, before it is needed.

## The window

- **Data in RAM** – how much is kept and the limit.
- **Reads from RAM** – the share of data read by programs that came from the kept fragments.
- **Learned data**, **RAM**, the time and speed of the last refresh (several GB/s means the data was in memory).
- **Drives** (HDD / SATA SSD / NVMe) to watch and **excluded folders**.
- **Settings** – limit, refresh interval, start with Windows, minimize to the tray, pause, clear learned data.
- **Most read files** – what is in memory and how hot it is.

## Speed test

The **Speed test** button checks whether the cache really helps on your computer. It takes a sample
(up to 512 MB) of the data Tune Cache keeps in RAM for the chosen drive and reads the same places of
the files twice, with the two tests known from CrystalDiskMark (SEQ1M Q1T1 and RND4K Q1T1, read only):

- **From the drive** - reads that bypass the Windows cache (`FILE_FLAG_NO_BUFFERING`), the way
  CrystalDiskMark measures. This is how long the read would take without the program.
- **From memory** - normal reads, the way programs and games read files.

The **Gain** column is the ratio of the two. When the program keeps no data from the drive yet (fresh install), the test creates a 256 MB test file on that drive, measures it and removes it.
CrystalDiskMark itself cannot show the difference: it always bypasses the cache and measures the bare drive.

<img src="docs/screenshots/speedtest.png" width="820" alt="Speed test window">

## Safe by design

- **No driver.** Writes go to the drive exactly as before.
- Files are opened read-only with full sharing, so other programs can write, move and delete them at any time.
- **The memory is not reserved.** The data sits in the Windows cache, which the system hands back to programs when they need it. The program leaves a reserve (1/8 of RAM, between 2 and 8 GB) and keeps less when memory is short.
- Cloud-only files (OneDrive) are skipped – reading them would download them again.
- No internet connections, no telemetry. The learned file paths stay in `tunecache-state.json` next to the program; *Clear learned data* deletes them.

## How it differs from PrimoCache

PrimoCache is a kernel driver that intercepts every block read and write. Tune Cache has no driver and relies on the Windows cache, so:

- it does **not** help programs that bypass that cache (unbuffered reads, DirectStorage games, some databases and virtual machines),
- it has **no deferred write** – holding writes in RAM needs a driver and risks data loss on a power cut,
- it has no SSD second level (L2) – RAM only,
- reads are learned from the moment the program starts; a file opened earlier by a running program is seen only after it is opened again.

The gain is largest on hard drives and SATA SSDs and small on a fast NVMe drive.

## Building

```powershell
# Rust (stable, MSVC)
.\build.ps1        # cargo build --release -> dist\tunecache.exe
```

Or download `tunecache.exe` from the [latest release](https://github.com/Atimaniac/Tune-Cache/releases/latest) – it needs no installation. Keep it in a folder you can write to: the settings and the learned data are saved next to the program.

Run `dist\tunecache.exe`. Without administrator rights the program keeps only previously learned data in memory; the *Restart as administrator* button turns learning on.

Parameters: `--minimized` (start minimized, used by autostart), `--demo` (sample data in the window, nothing is tracked or loaded).

Tests: `cargo test`. Tests marked `#[ignore]` need Windows (and administrator for `trace_live`): `cargo test -- --ignored --nocapture`.

## License

GPL-3.0-or-later – see [LICENSE](LICENSE). Third-party components: [THIRD-PARTY.md](THIRD-PARTY.md).
