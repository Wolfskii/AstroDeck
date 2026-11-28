# GPUI migration resource comparison

The latest Windows process-tree sample captured 2026-11-29 at 00:54 +01:00.
Both apps showed Home at 1920×667 and 96 DPI with the same clock, Gothenburg
weather at 1°C, and an audio-visualizer waveform; neither showed a track title.
The displayed Home state was matched. The scene rendering differs because Tauri
renders animated WebGL effects while GPUI uses native gradients and particles.

| Scenario | Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Home, matched visible state | Tauri | 1.7% | 2.0% | 4.9% | 9.0% | 464.1 MiB | 467.1 MiB |
| Home, matched visible state | GPUI | 0.4% | 1.0% | 0.0% | 0.0% | 115.2 MiB | 115.2 MiB |
| GPUI minus Tauri | — | -1.3 pp | -1.0 pp | -4.9 pp | -9.0 pp | -348.9 MiB | -351.9 MiB |

The sample used a 10-second warmup and 30 one-second samples. Tauri was the
installed build dated 2026-10-26 (PID 30256). GPUI was a release build of commit
`0048350` (PID 3508). The [HTML report](../artifacts/performance-home-comparison.html)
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
