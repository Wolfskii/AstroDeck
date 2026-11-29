# GPUI resource sample

Simultaneous Windows process-tree sample captured 2026-11-29 at 20:50 +01:00.
Both visible Home windows showed the same paused media session (`Born Under a Bad
Sign` by Jimi Hendrix), Overcast weather at 1°C, clock, waveform, and transport
controls. Client areas were 1920×720 at 96 DPI on separate monitors.

| Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Tauri | 6.7% | 7.0% | 10.1% | 18.0% | 438.3 MiB | 441.4 MiB |
| GPUI | 0.3% | 1.0% | 0.9% | 1.0% | 131.2 MiB | 132.8 MiB |
| GPUI minus Tauri | -6.4 pp | -6.0 pp | -9.2 pp | -17.0 pp | -307.1 MiB | -308.6 MiB |

The sampler used a 10-second warmup and 30 one-second samples, attaching to
Tauri PID 29132 and GPUI PID 3048. Tauri was the installed build dated
2026-10-26. GPUI refreshed its cached Home shader once during the sample after a
palette hue change. The
[HTML report](../artifacts/performance-home-comparison.html) includes capture
time, process IDs, and the workload note.

The measurements cover process trees; Tauri includes WebView2 child processes.
CPU is normalized by logical processor count. GPU readings are summed Windows
engine counters and can be driver-dependent. Working-set sums may double-count
shared pages. GPUI renders the Home mesh shader's first frame and grain into a
cached software texture; Tauri continues the animated WebGL shader. The GPUI
texture is generated during initial rendering and that startup work is excluded
from this steady-state sample. Each app generated its own random background
hue. These differences mean the readings do not isolate framework cost or prove
a general performance gain. The [sampler](../scripts/compare-desktop-performance.ps1)
supports simultaneous sampling of existing processes.
