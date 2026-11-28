# GPUI migration resource comparison

This Windows sample compares Tauri and GPUI while both show the same paused
Spotify track (`Inner Light` by Elderbrook). Both windows were visible on
separate monitors at 1920×667 and 96 DPI. The GPUI app loads the same saved
Spotify session and cover artwork. CPU and working-set RAM include each app's
process tree; GPU is summed from Windows GPU-engine counters.

| Scenario | Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Spotify, paused track | Tauri | 2.0% | 3.0% | 4.8% | 14.0% | 446.7 MiB | 447.3 MiB |
| Spotify, paused track | GPUI | 0.0% | 0.0% | 0.0% | 0.0% | 111.6 MiB | 111.9 MiB |
| GPUI minus Tauri | — | -2.0 pp | -3.0 pp | -4.8 pp | -14.0 pp | -335.1 MiB | -335.4 MiB |

Captured 2026-11-28 at 22:19 +01:00 with a 10-second warmup and 30 one-second
samples. Tauri was the installed build dated 2026-10-26 (PID 30256). GPUI was
release build commit `e1b2026` (PID 26944). The [HTML report](../artifacts/performance-spotify-comparison.html)
records the capture time, attached process IDs, and formatted table.

This sample shows lower observed CPU, GPU, and memory use for the GPUI process
tree on this run. It does not establish a general performance gain. GPUI still
lacks Tauri's animated WebGL scene effects, so the GPU work is not visually
equivalent. Tauri's measured tree includes its WebView2 child
processes; GPUI is a native process. That difference is part of the application
footprint being measured.

CPU is normalized by logical processor count and rounded to one decimal place;
0.0% does not mean no work occurred. GPU values are driver-dependent and summed
across engines, capped at 100%. Working-set sums can count shared pages more
than once. One-second samples can miss brief spikes or short-lived children.
An earlier launched Home sample was excluded: the repo Tauri binary opened a
blank WebView beside the already running installed app, so it did not represent
a valid idle workload.

Reproduce the attached measurement after arranging both applications on the
same page, display size, data, and playback state:

```powershell
./scripts/compare-desktop-performance.ps1 `
  -TauriExecutable ./src-tauri/target/release/astrodeck.exe `
  -GpuiExecutable ./apps/astrodeck-gpui/target/release/astrodeck-gpui.exe `
  -TauriProcessId 30256 -GpuiProcessId 45656 `
  -WarmupSeconds 10 -Seconds 30 `
  -OutputPath ./artifacts/performance-spotify-comparison.html
```
