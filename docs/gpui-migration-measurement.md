# GPUI migration resource comparison

The latest Windows process-tree sample captured 2026-11-29 at 00:50 +01:00.
Both apps showed Home at 1920×667 and 96 DPI with Gothenburg weather rounded to
1°C. Tauri retained a paused system-media track; the fresh GPUI process had no
eligible OS media session and showed no track. The resource readings are
therefore a process-footprint comparison, not a matched active-media benchmark.
GPU work also differs because Tauri renders animated WebGL effects while GPUI
uses native gradients and particles.

| Scenario | Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Home, Tauri media retained | Tauri | 1.9% | 3.0% | 10.9% | 19.0% | 489.5 MiB | 492.0 MiB |
| Home, GPUI media absent | GPUI | 0.3% | 1.0% | 0.0% | 0.0% | 114.2 MiB | 114.3 MiB |
| GPUI minus Tauri | — | -1.6 pp | -2.0 pp | -10.9 pp | -19.0 pp | -375.3 MiB | -377.7 MiB |

The sample used a 10-second warmup and 30 one-second samples. Tauri was the
installed build dated 2026-10-26 (PID 30256). GPUI was a release build of commit
`0048350` (PID 3508). The [HTML report](../artifacts/performance-home-comparison.html)
contains the process IDs and sample details. The earlier matched paused-media
sample was on commit `54bbab7` and can be found in Git history.

The measurements include each app's process tree. Tauri includes WebView2 child
processes; GPUI is a native process. CPU is normalized by logical processor
count. GPU values are driver-dependent summed engine utilization, capped at
100%. Working-set sums may count shared pages more than once. One-second samples
can miss brief spikes and short-lived children. These results describe these
specific builds and this workload; they do not isolate framework cost or prove
a general performance gain.

The [sampler](../scripts/compare-desktop-performance.ps1) attaches to running
process trees and accepts `-ScenarioNote` for HTML output. For a fairer follow-up,
use the same page, media state, window size, and DPI in both apps.
