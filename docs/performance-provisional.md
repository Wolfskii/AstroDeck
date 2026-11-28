# GPUI resource sample

Latest Windows process-tree reading, captured 2026-11-29 at 00:54 +01:00.
Both windows showed Home at 1920×667 and 96 DPI, the same clock and Gothenburg
weather at 1°C, and an audio-visualizer waveform; neither showed a track title.

| Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Tauri | 1.7% | 2.0% | 4.9% | 9.0% | 464.1 MiB | 467.1 MiB |
| GPUI | 0.4% | 1.0% | 0.0% | 0.0% | 115.2 MiB | 115.2 MiB |
| GPUI minus Tauri | -1.3 pp | -1.0 pp | -4.9 pp | -9.0 pp | -348.9 MiB | -351.9 MiB |

The sample used a 10-second warmup and 30 one-second samples. Tauri was the
installed build dated 2026-10-26 (PID 30256); GPUI was a release build of commit
`0048350` (PID 3508). The [HTML report](../artifacts/performance-home-comparison.html)
includes the sample window, process IDs, and workload caveat. Earlier samples
are preserved in Git history.

The displayed Home state was matched. The scene rendering was not: Tauri's
animated WebGL effects differ from GPUI's native gradients and particles, and
the Tauri process tree includes WebView2 children while GPUI is a native
process. These readings do not isolate framework cost or establish a general
performance gain.

CPU is normalized by the 16 logical processors and rounded to one decimal place.
GPU counters are driver-dependent and summed across engines, capped at 100%.
Working-set sums may count shared pages more than once. One-second samples can
miss brief spikes and short-lived children. The [sampler](../scripts/compare-desktop-performance.ps1)
accepts `-ScenarioNote` so future reports record workload differences in the
HTML itself.
