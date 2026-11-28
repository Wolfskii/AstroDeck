# GPUI resource sample

Latest Windows process-tree reading, captured 2026-11-29 at 00:50 +01:00.
Both windows showed Home at 1920×667 and 96 DPI with Gothenburg weather at 1°C.
Tauri retained a paused system-media track; the GPUI window had no eligible OS
media session and showed no track. This is a process-footprint reading, not a
matched active-media benchmark.

| Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Tauri | 1.9% | 3.0% | 10.9% | 19.0% | 489.5 MiB | 492.0 MiB |
| GPUI | 0.3% | 1.0% | 0.0% | 0.0% | 114.2 MiB | 114.3 MiB |
| GPUI minus Tauri | -1.6 pp | -2.0 pp | -10.9 pp | -19.0 pp | -375.3 MiB | -377.7 MiB |

The sample used a 10-second warmup and 30 one-second samples. Tauri was the
installed build dated 2026-10-26 (PID 30256); GPUI was a release build of commit
`0048350` (PID 3508). The [HTML report](../artifacts/performance-home-comparison.html)
includes the sample window, process IDs, and workload caveat. Earlier samples
are preserved in Git history.

The readings show lower observed resource use for this run, but the UI workload
was not identical: Tauri's animated WebGL background and retained media session
were active while GPUI uses a native gradient and had no media track. The Tauri
process tree includes WebView2 children; GPUI is a native process. These results
do not isolate framework cost or establish a general performance gain.

CPU is normalized by the 16 logical processors and rounded to one decimal place.
GPU counters are driver-dependent and summed across engines, capped at 100%.
Working-set sums may count shared pages more than once. One-second samples can
miss brief spikes and short-lived children. The [sampler](../scripts/compare-desktop-performance.ps1)
accepts `-ScenarioNote` so future reports record workload differences in the
HTML itself.
