# GPUI resource sample

Simultaneous Windows process-tree sample captured 2026-11-30 at 12:13 +01:00.
Both visible Home windows showed the same paused media session (`Born Under a
Bad Sign` by Jimi Hendrix), Overcast weather at 1°C, clock, and transport
controls. Client areas were 1920×720 at 96 DPI on separate displays.

| Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Tauri | 6.7% | 7.0% | 9.0% | 12.0% | 409.8 MiB | 409.9 MiB |
| GPUI | 0.0% | 0.0% | 0.0% | 0.0% | 113.3 MiB | 113.9 MiB |
| GPUI minus Tauri | -6.7 pp | -7.0 pp | -9.0 pp | -12.0 pp | -296.5 MiB | -296.0 MiB |

The sampler used a 10-second warmup and 30 one-second samples, attaching to
Tauri PID 30208 and GPUI PID 18464. Tauri was the installed build dated
2026-10-26. The GPUI playback waveform was idle during this paused-media
sample. The
[HTML report](../artifacts/performance-home-comparison.html) includes capture
time, process IDs, and the workload note.

The measurements cover process trees; Tauri includes WebView2 child processes.
CPU is normalized by logical processor count. GPU readings are summed Windows
engine counters and can be driver-dependent. Working-set sums may double-count
shared pages. GPUI renders the Home mesh shader's first frame and grain into a
cached software texture; Tauri continues the animated WebGL shader. The GPUI
texture is generated during initial rendering and that startup work is excluded
from this steady-state sample. These differences mean the readings do not
isolate framework cost or prove a general performance gain. The
[sampler](../scripts/compare-desktop-performance.ps1) supports simultaneous
sampling of existing processes. The paused workload does not measure GPUI's
60-FPS waveform animation while music plays.
