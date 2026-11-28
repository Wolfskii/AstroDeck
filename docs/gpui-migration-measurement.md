# GPUI migration resource comparison

This Windows sample compares Tauri and GPUI while both show the same paused
Spotify track (`Inner Light` by Elderbrook), at the same full-screen size and
on the same display. The GPUI app now loads the same saved Spotify session and
cover artwork. CPU and working-set RAM include each app's process tree; GPU is
summed from Windows GPU-engine counters.

| Scenario | Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Spotify, paused track | Tauri | 1.5% | 2.0% | 8.3% | 13.0% | 487.9 MiB | 488.4 MiB |
| Spotify, paused track | GPUI | 0.0% | 1.0% | 0.0% | 0.0% | 108.2 MiB | 108.2 MiB |
| GPUI minus Tauri | — | -1.5 pp | -1.0 pp | -8.3 pp | -13.0 pp | -379.7 MiB | -380.2 MiB |

Captured 2026-11-28 at 21:08 +01:00 with a 10-second warmup and 30 one-second
samples. Tauri was the installed build dated 2026-10-26 (PID 30256). GPUI was
release build commit `16486ae` (PID 45656, built at 21:06). The [HTML report](../artifacts/performance-spotify-comparison.html)
records the captured process IDs and raw formatted table.

This sample shows lower observed CPU, GPU, and memory use for the GPUI process
tree on this run. It does not establish a general performance gain. GPUI still
lacks Tauri's animated WebGL scene effects and grain texture, so the GPU work is
not visually equivalent. Tauri's measured tree includes its WebView2 child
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
