# GPUI resource sample

Simultaneous Windows process-tree sample captured 2026-11-29 at 20:29 +01:00.
Both visible Home windows showed the same media session (`Born Under a Bad
Sign` by Jimi Hendrix), Overcast weather at 1°C, clock, waveform, and transport
controls. Client areas were 1920×720 at 96 DPI on separate monitors.

| Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Tauri | 6.5% | 7.0% | 10.5% | 18.0% | 431.7 MiB | 432.6 MiB |
| GPUI | 0.4% | 2.0% | 1.0% | 1.0% | 123.1 MiB | 123.4 MiB |
| GPUI minus Tauri | -6.1 pp | -5.0 pp | -9.5 pp | -17.0 pp | -308.6 MiB | -309.2 MiB |

The sampler used a 10-second warmup and 30 one-second samples, attaching to
Tauri PID 29132 and GPUI PID 34820. Tauri was the installed build dated
2026-10-26; GPUI was release commit `ce7e9dc`. The
[HTML report](../artifacts/performance-home-comparison.html) includes capture
time, process IDs, and the workload note.

The measurements cover process trees; Tauri includes WebView2 child processes.
CPU is normalized by logical processor count. GPU readings are summed Windows
engine counters and can be driver-dependent. Working-set sums may double-count
shared pages. Tauri's animated WebGL scene differs from GPUI's cached native
color field and particles, so the readings do not isolate framework cost or
prove a general performance gain. The [sampler](../scripts/compare-desktop-performance.ps1)
supports simultaneous sampling of existing processes.
