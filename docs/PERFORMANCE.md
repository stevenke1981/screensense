# Performance

Measured on the development machine, on the debug build, with
[`scripts/measure-performance.ps1`](../scripts/measure-performance.ps1). Every
number is the `screensense` sensor process only: `TotalProcessorTime` for CPU,
`WorkingSet64` and `PrivateMemorySize64` for memory, `Threads.Count` for threads.
The window is this script's own fixture, so capture and OCR only ever look at
pixels the script drew.

Host: Windows 11 x64, 24 logical processors, 1920×1080 at 144 DPI. The release
build (`cargo build --release`) is not measured here; it is faster, not slower.
The percentages are of **one core**; "of the machine" divides by the logical
processor count.

| Situation | CPU (one core) | CPU (machine) | Working set | Private | Threads | Stored |
|---|---|---|---|---|---|---|
| **Away** — no input, so the sensor reports the user idle | 0.00 % | 0.00 % | 24.9 MB | 11.6 MB | 6 | 0 images |
| **Steady** — present, reading a static window, default back-off | 1.01 % | 0.04 % | 43.8 MB | 26.9 MB | 7 | 1 image / 20 s |
| **Busy** — a window changing every second, fastest allowed interval | 35.0 % | 1.46 % | 44.4 MB | 29.0 MB | 7 | 21 images / 20 s |

## What the numbers mean

- **Away is free.** With no keyboard or mouse input for `idle_threshold_s`
  (2 minutes by default), the sensor stops tracking and capturing entirely: one
  foreground-window poll per second and a heartbeat every 5 s, which rounds to
  0 ms of measured CPU. The memory that remains is the runtime, the SQLite
  connection and the two worker threads.
- **Steady is cheap.** The gate backs off while nothing changes: the first look
  after `dwell_s`, then every `min_interval_s`, doubling to `max_interval_s`
  (30 s) while the thumbnail does not change. OCR runs only on a change or after
  `refresh_s` (180 s). That is about 1 % of one core, which is the cost the design
  aims for: "cheap when nothing happens".
- **Busy is the worst case, not a normal one.** `min_interval_s = 1 s` with
  `refresh_s = 1 s` means a window grab, a diff and a full OCR pass every second.
  Windows OCR on a 900×300 window is the dominant cost. A user flipping between
  windows and typing does not produce this: the interval has to be configured
  down to 1 s *and* the picture has to change every second. The default
  (3 s → 30 s) sits between the Steady and Busy rows.
- **Memory does not grow with time.** Working set after 20 s and after 35 s was
  the same (24 MB away, 44 MB busy). Images go to disk; the two JPEG-bearing
  buffers are reused. Retention keeps the database and `images/` bounded
  (`retention.images_hours`, `max_images_mb`, `frames_days`, `timeline_days`).

## Reproducing it

```powershell
cargo build -p screensense
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\measure-performance.ps1 -Seconds 20
```

The script writes `%TEMP%\screensense-performance.txt` and deletes its temporary
data directory. It refuses to run if the fixture window cannot take the
foreground, because the alternative would be measuring the cost of reading
somebody else's screen.

## Known limits of these measurements

- One machine, one display, one DPI scale, one OCR language (`zh-Hant-TW`).
- The debug build. Optimised builds do less work per look, so treat these as an
  upper bound.
- The busy row depends on how expensive the platform OCR is for the language pack
  installed; a machine with several OCR languages installed may differ.
- Memory is the working set, not the committed size under memory pressure, and
  Windows trims a background process's working set over time.