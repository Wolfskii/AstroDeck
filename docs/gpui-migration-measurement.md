# GPUI migration resource comparison

This simultaneous Windows process-tree sample was captured on 2026-11-30 at
12:13 +01:00. Both visible Home windows showed the same paused Windows media
session, `Born Under a Bad Sign` by Jimi Hendrix, Gothenburg Overcast weather at
1°C, the clock, and transport controls. Both client areas measured 1920×720 at
96 DPI. Tauri ran on DISPLAY2 and GPUI on DISPLAY1.

| Scenario | Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Home, paused media | Tauri | 6.7% | 7.0% | 9.0% | 12.0% | 409.8 MiB | 409.9 MiB |
| Home, paused media | GPUI | 0.0% | 0.0% | 0.0% | 0.0% | 113.3 MiB | 113.9 MiB |
| GPUI minus Tauri | — | -6.7 pp | -7.0 pp | -9.0 pp | -12.0 pp | -296.5 MiB | -296.0 MiB |

The sampler used a 10-second warmup and 30 one-second samples, attaching to the
existing Tauri PID 30208 and GPUI PID 18464. Tauri was the installed build dated
2026-10-26. GPUI was rebuilt from the migration branch with the Settings parity
pass and smooth playback waveform animation. The waveform animation was idle
because the media session was paused. The
[HTML report](../artifacts/performance-home-comparison.html) records the
scenario, process IDs, capture time, and readings.

Measurements include each app's process tree. Tauri includes WebView2 child
processes; GPUI is native. CPU is normalized by logical processor count. GPU
values are driver-dependent summed engine utilization, capped at 100%. Working
set sums may count shared pages more than once. One-second samples can miss brief
spikes and short-lived children. The windows stayed visible on separate
displays. The Home mesh background is generated into a cached texture by
software using Tauri's shader composition and grain. GPUI shows this initial
frame as a static image while Tauri continues the animated WebGL shader; the
GPUI image generation happens during initial rendering and is excluded from the
steady-state sample. The sample includes the paused media workload, not the
60-FPS playback waveform. These results compare the measured builds and
workload; they do not isolate framework cost or prove a general performance
gain.
