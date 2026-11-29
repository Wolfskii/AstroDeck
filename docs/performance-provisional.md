# GPUI resource sample

Windows process-tree sample captured 2026-11-29 at 18:24 +01:00. Both apps
showed Home at 1920×720 and 96 DPI with the same active track (`Born Under a
Bad Sign` by Jimi Hendrix), Overcast weather at 1°C, clock, waveform, and
transport controls.

| Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Tauri | 6.8% | 7.0% | 10.7% | 17.0% | 431.3 MiB | 432.8 MiB |
| GPUI | 0.5% | 1.0% | 1.0% | 1.0% | 131.8 MiB | 132.6 MiB |
| GPUI minus Tauri | -6.3 pp | -6.0 pp | -9.7 pp | -16.0 pp | -299.5 MiB | -300.2 MiB |

The sample used a 10-second warmup and 30 one-second samples. Tauri was the
installed build dated 2026-10-26 (PID 29132); GPUI was release commit
`a44ef46` (PID 6212). The [HTML report](../artifacts/performance-home-comparison.html)
contains the scenario note and process IDs.

The Home page and media track match. Tauri's animated WebGL scene differs from
GPUI's native gradients and particles. Tauri's process tree includes WebView2
children, while GPUI is native. These samples do not isolate framework cost or
establish a general performance gain.

CPU is normalized by 16 logical processors and rounded to one decimal place.
GPU counters are driver-dependent and summed across engines, capped at 100%.
Working-set sums may count shared pages more than once. One-second samples can
miss brief spikes and short-lived children. The [sampler](../scripts/compare-desktop-performance.ps1)
accepts `-ScenarioNote` to record workload differences.
