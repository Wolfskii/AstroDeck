# GPUI migration resource comparison

The latest Windows process-tree sample captured 2026-11-29 at 01:05 +01:00.
Both apps showed Home at 1920×667 and 96 DPI with the same playing track
(`Everybody Wants To Rule The World` by Tears For Fears), transport controls,
clock, Gothenburg weather at 1°C, and waveform. The displayed Home state was
matched. Scene rendering differs because Tauri renders animated WebGL effects
while GPUI uses native gradients and particles.

| Scenario | Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Home, matched active-media state | Tauri | 2.7% | 3.0% | 11.7% | 16.0% | 502.9 MiB | 504.7 MiB |
| Home, matched active-media state | GPUI | 0.2% | 1.0% | 0.0% | 0.0% | 113.3 MiB | 113.3 MiB |
| GPUI minus Tauri | — | -2.5 pp | -2.0 pp | -11.7 pp | -16.0 pp | -389.6 MiB | -391.4 MiB |

The sample used a 10-second warmup and 30 one-second samples. Tauri was the
installed build dated 2026-10-26 (PID 30256). GPUI was a release build of commit
`a69ae46` (PID 23780). The [HTML report](../artifacts/performance-home-comparison.html)
contains the process IDs and sample details. The earlier matched paused-media
sample was on commit `54bbab7` and can be found in Git history.

The measurements include each app's process tree. Tauri includes WebView2 child
processes; GPUI is a native process. CPU is normalized by logical processor
count. GPU values are driver-dependent summed engine utilization, capped at
100%. Working-set sums may count shared pages more than once. One-second samples
can miss brief spikes and short-lived children. Because the animated WebGL and
native scene effects differ, the GPU delta is not a controlled renderer-only
comparison. These readings do not isolate framework cost or prove a general
performance gain.

The [sampler](../scripts/compare-desktop-performance.ps1) attaches to running
process trees and accepts `-ScenarioNote` for HTML output. For a fairer follow-up,
use the same page, media state, window size, and DPI in both apps.
