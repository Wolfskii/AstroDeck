# GPUI resource sample

Latest Windows process-tree sample, captured 2026-11-29 at 01:21 +01:00. Both
apps showed Home at 1920×667 and 96 DPI with active media, clock, waveform,
transport, and Gothenburg Overcast at 1°C. Tracks differed: Tauri showed
`Devil Woman` by Cliff Richard, while GPUI showed `Wanderlust` by The Weeknd.

| Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Tauri | 6.9% | 7.0% | 4.6% | 13.0% | 510.9 MiB | 514.1 MiB |
| GPUI | 0.6% | 2.0% | 0.1% | 1.0% | 130.9 MiB | 130.9 MiB |
| GPUI minus Tauri | -6.3 pp | -5.0 pp | -4.5 pp | -12.0 pp | -380.0 MiB | -383.2 MiB |

The sampler used a 10-second warmup and 30 one-second samples. Tauri was the
installed build dated 2026-10-26 (PID 30256); GPUI was release commit
`6fb651d` (PID 43984). The [HTML report](../artifacts/performance-home-comparison.html)
contains the workload note and process IDs. Earlier comparison samples remain
in Git history.

The page and window geometry were matched; the media tracks and scene renderers
were not. Tauri uses animated WebGL, GPUI uses native gradients and particles,
and Tauri's process tree includes WebView2 children. These measurements do not
isolate framework cost or establish a general performance gain.

CPU is normalized by 16 logical processors and rounded to one decimal place.
GPU counters are driver-dependent and summed across engines, capped at 100%.
Working-set sums may count shared pages more than once. One-second samples can
miss brief spikes and short-lived children. The [sampler](../scripts/compare-desktop-performance.ps1)
accepts `-ScenarioNote` to record workload differences in the report.
