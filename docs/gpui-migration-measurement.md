# GPUI migration resource comparison

This Windows process-tree sample was captured 2026-11-29 at 18:24 +01:00.
Both apps showed Home at 1920×720 and 96 DPI with the same active track,
`Born Under a Bad Sign` by Jimi Hendrix, Gothenburg Overcast weather at 1°C,
the clock, waveform, and transport controls. Tauri renders its animated scene
with WebGL; GPUI uses native gradients and particles.

| Scenario | Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Home, matched media | Tauri | 6.8% | 7.0% | 10.7% | 17.0% | 431.3 MiB | 432.8 MiB |
| Home, matched media | GPUI | 0.5% | 1.0% | 1.0% | 1.0% | 131.8 MiB | 132.6 MiB |
| GPUI minus Tauri | — | -6.3 pp | -6.0 pp | -9.7 pp | -16.0 pp | -299.5 MiB | -300.2 MiB |

The sample used a 10-second warmup followed by 30 one-second samples. Tauri
was the installed build dated 2026-10-26 (PID 29132). GPUI was the release
build of commit `a44ef46` (PID 6212). The [HTML report](../artifacts/performance-home-comparison.html)
contains the scenario note, process IDs, and rounded measurements.

Measurements include each app's process tree. Tauri includes WebView2 child
processes; GPUI is native. CPU is normalized by logical processor count. GPU
values are driver-dependent summed engine utilization, capped at 100%. Working
set sums may count shared pages more than once. One-second samples can miss brief
spikes and short-lived children. The Home page, media track, and geometry match,
but scene renderers differ, so this does not isolate framework cost or prove a
general performance gain.

The [sampler](../scripts/compare-desktop-performance.ps1) can attach to running
process trees and accepts `-ScenarioNote` so workload differences are included
in the HTML report.
