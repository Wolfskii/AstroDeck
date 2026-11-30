# GPUI resource sample

Simultaneous Windows process-tree sample captured 2026-11-30 at 12:41 +01:00.
Both current app builds showed the Home page with the same paused Windows media
session. GPUI used a low-amplitude animated cached scene texture; its playback
waveform was idle. The sample used a 10-second warmup and 30 one-second
samples, attaching to Tauri PID 30208 and GPUI PID 3288.

| Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Tauri | 6.8% | 7.0% | 9.1% | 14.0% | 429.9 MiB | 430.5 MiB |
| GPUI | 0.5% | 2.0% | 3.3% | 14.0% | 128.7 MiB | 129.4 MiB |
| GPUI minus Tauri | -6.3 pp | -5.0 pp | -5.8 pp | 0.0 pp | -301.2 MiB | -301.1 MiB |

The [HTML report](../artifacts/performance-home-comparison.html) includes
capture time, process IDs, and workload note. See the
[migration measurement](gpui-migration-measurement.md) for method and limits.
GPU readings are summed Windows engine counters and can be driver-dependent.
Working-set sums may double-count shared pages. This sample does not measure
GPUI's playback waveform while music plays or isolate framework cost.
