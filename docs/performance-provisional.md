# GPUI resource sample

Simultaneous Windows process-tree sample captured 2026-11-30 at 12:37 +01:00.
Both current app builds showed the Home page with the same paused Windows media
session. The GPUI playback waveform was idle. The sample used a 10-second
warmup and 30 one-second samples, attaching to Tauri PID 30208 and GPUI PID
34488.

| Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Tauri | 6.8% | 7.0% | 9.6% | 18.0% | 429.4 MiB | 430.3 MiB |
| GPUI | 0.0% | 0.0% | 0.9% | 1.0% | 120.9 MiB | 121.3 MiB |
| GPUI minus Tauri | -6.8 pp | -7.0 pp | -8.7 pp | -17.0 pp | -308.5 MiB | -309.0 MiB |

The [HTML report](../artifacts/performance-home-comparison.html) includes
capture time, process IDs, and workload note. See the
[migration measurement](gpui-migration-measurement.md) for method and limits.
GPU readings are summed Windows engine counters and can be driver-dependent.
Working-set sums may double-count shared pages. This sample does not measure
GPUI's playback waveform while music plays or isolate framework cost.
