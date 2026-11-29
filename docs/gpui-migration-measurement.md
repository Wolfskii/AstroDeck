# GPUI migration resource comparison

The latest Windows process-tree sample was captured 2026-11-29 at 01:21 +01:00.
Both apps were visible on Home at 1920×667 and 96 DPI with an active media
session, Gothenburg Overcast weather at 1°C, clock, waveform, and transport.
Tracks differed: Tauri showed `Devil Woman` by Cliff Richard; GPUI showed
`Wanderlust` by The Weeknd. Tauri renders animated WebGL effects while GPUI uses
native gradients and particles, so this compares the same page and geometry,
not an identical media or renderer workload.

| Scenario | Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Home, active media | Tauri | 6.9% | 7.0% | 4.6% | 13.0% | 510.9 MiB | 514.1 MiB |
| Home, active media | GPUI | 0.6% | 2.0% | 0.1% | 1.0% | 130.9 MiB | 130.9 MiB |
| GPUI minus Tauri | — | -6.3 pp | -5.0 pp | -4.5 pp | -12.0 pp | -380.0 MiB | -383.2 MiB |

The sample used a 10-second warmup followed by 30 one-second samples. Tauri was
the installed build dated 2026-10-26 (PID 30256). GPUI was the release build of
commit `6fb651d` (PID 43984). The [HTML report](../artifacts/performance-home-comparison.html)
contains the sample note, process IDs, and raw rounded values. An earlier
matched-track sample on commit `a69ae46` and the paused-media baseline on
`54bbab7` are available in Git history.

Measurements include each app's process tree. Tauri includes WebView2 child
processes; GPUI is native. CPU is normalized by logical processor count. GPU
values are driver-dependent summed engine utilization, capped at 100%. Working
set sums may count shared pages more than once. One-second samples can miss brief
spikes and short-lived children. These samples do not isolate framework cost or
prove a general performance gain.

The [sampler](../scripts/compare-desktop-performance.ps1) can attach to running
process trees and accepts `-ScenarioNote` so workload differences are included
in the HTML report.
