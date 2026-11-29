# GPUI migration resource comparison

This simultaneous Windows process-tree sample was captured on 2026-11-29 at
20:50 +01:00. Both visible Home windows showed the same paused Windows media session,
`Born Under a Bad Sign` by Jimi Hendrix, Gothenburg Overcast weather at 1°C,
the clock, waveform, and transport controls. Both client areas measured
1920×720 at 96 DPI. Tauri ran on DISPLAY1 and GPUI on DISPLAY2.

| Scenario | Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Home, matched media | Tauri | 6.7% | 7.0% | 10.1% | 18.0% | 438.3 MiB | 441.4 MiB |
| Home, matched media | GPUI | 0.3% | 1.0% | 0.9% | 1.0% | 131.2 MiB | 132.8 MiB |
| GPUI minus Tauri | — | -6.4 pp | -6.0 pp | -9.2 pp | -17.0 pp | -307.1 MiB | -308.6 MiB |

The sampler used a 10-second warmup and 30 one-second samples, attaching to the
existing Tauri PID 29132 and GPUI PID 3048. Tauri was the installed build dated
2026-10-26. GPUI was the release build including the cached mesh shader renderer,
album-driven Home palettes, and 18-second hue refresh. The
[HTML report](../artifacts/performance-home-comparison.html) records the
scenario, process IDs, capture time, and rounded readings.

Measurements include each app's process tree. Tauri includes WebView2 child
processes; GPUI is native. CPU is normalized by logical processor count. GPU
values are driver-dependent summed engine utilization, capped at 100%. Working
set sums may count shared pages more than once. One-second samples can miss brief
spikes and short-lived children. The windows stayed visible on separate
monitors. The Home mesh background is generated into a cached texture by
software using Tauri's shader composition and grain. GPUI shows this initial
frame as a static image while Tauri continues the animated WebGL shader; the
GPUI image generation happens during initial rendering and is excluded from the
steady-state sample. The sample included one palette-driven image regeneration.
Each app also generates its own random background hue.
These results compare the measured builds and
workload; they do not isolate framework cost or prove a general performance
gain.

The [sampler](../scripts/compare-desktop-performance.ps1) can attach to two
running process trees, measure them simultaneously, and record a scenario note.
