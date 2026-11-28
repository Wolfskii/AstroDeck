# GPUI migration resource comparison

These Windows samples compare the Tauri app with the GPUI port. GPU values come
from per-process Windows GPU-engine counters. CPU and working-set RAM include
the app process tree. The GPUI player now reads the same saved Spotify session,
and the active-player run used the same paused `Inner Light` track, display, and
full-screen size in both apps.

## Captured results

| Scenario | Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Home idle | Tauri | 0.0% | 0.0% | unavailable | unavailable | 53.3 MiB | 53.5 MiB |
| Home idle | GPUI | 0.0% | 0.0% | 0.0% | 0.0% | 115.2 MiB | 115.3 MiB |
| Home idle | GPUI minus Tauri | 0.0 pp | 0.0 pp | unavailable | unavailable | +61.9 MiB | +61.8 MiB |
| Spotify, paused track | Tauri | 1.6% | 2.0% | 11.5% | 12.0% | 486.4 MiB | 486.7 MiB |
| Spotify, paused track | GPUI | 0.0% | 1.0% | 0.0% | 0.0% | 117.2 MiB | 117.3 MiB |
| Spotify, paused track | GPUI minus Tauri | -1.6 pp | -1.0 pp | -11.5 pp | -12.0 pp | -369.2 MiB | -369.4 MiB |

The Home idle sample was captured at 20:39 on 2026-11-28 by launching each
release executable separately, with a 10-second warmup and 30 one-second
samples. The Spotify sample was captured at 20:47 by attaching to the already
open installed Tauri process (PID 30256, build dated 2026-10-26) and the GPUI
release process (PID 42364, current branch build), with the same warmup and
sample window. The live Spotify player was paused during capture.

## Reading the results

The active Spotify sample shows GPUI using 369.2 MiB less average working set,
1.6 percentage points less average CPU, and 11.5 percentage points less
reported GPU utilization. The Home idle sample shows GPUI using 61.9 MiB more
average RAM, with CPU rounded to the same value. These measurements describe
these runs and do not establish a general performance gain.

Visual parity is still incomplete: GPUI does not reproduce Tauri's animated
WebGL scene effects, and the installed Tauri build differs in age from the
current GPUI build. Tauri's GPU activity therefore includes visual work absent
from GPUI. The active Spotify result is useful for comparing the observed app
process trees, but it is not a fully like-for-like rendered workload. In the
active sample, Tauri's tree includes its WebView2 child processes; GPUI is a
native process. That difference is part of the real app footprint.

CPU is normalized by logical processor count and rounded to one decimal place;
0.0% does not mean no work occurred. Tauri GPU values were unavailable in the
Home sample, while both process trees exposed GPU counters in the Spotify run.
GPU values are summed across engines and capped at 100%. Working-set sums can
count shared pages more than once. One-second samples can miss brief spikes and
short-lived children. The already running installed AstroDeck and Spotify
processes were excluded from the Home sample. The Spotify sample used the
already running Tauri and GPUI process trees.

## Reproducing the samples

Launch mode:

```powershell
./scripts/compare-desktop-performance.ps1 `
  -TauriExecutable ./src-tauri/target/release/astrodeck.exe `
  -GpuiExecutable ./apps/astrodeck-gpui/target/release/astrodeck-gpui.exe `
  -WarmupSeconds 10 -Seconds 30 `
  -OutputPath ./artifacts/performance-home-comparison.html
```

Attached mode (both apps must already be showing the same page and workload):

```powershell
./scripts/compare-desktop-performance.ps1 `
  -TauriExecutable ./src-tauri/target/release/astrodeck.exe `
  -GpuiExecutable ./apps/astrodeck-gpui/target/release/astrodeck-gpui.exe `
  -TauriProcessId 30256 -GpuiProcessId 42364 `
  -WarmupSeconds 10 -Seconds 30 `
  -OutputPath ./artifacts/performance-spotify-comparison.html
```

The [Home idle report](../artifacts/performance-home-comparison.html) records
the first sample. The [active Spotify report](../artifacts/performance-spotify-comparison.html)
records the attached process IDs and the second sample.
