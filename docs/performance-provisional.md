# Provisional GPUI resource samples

Windows release-build measurements from 2026-11-28. The Home idle run launched
each build separately. The active Spotify run attached to both apps already
showing the same paused `Inner Light` track at the same full-screen size. Each
run used a 10-second warmup and 30 one-second samples.

| Scenario | Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Home idle | Tauri | 0.0% | 0.0% | unavailable | unavailable | 53.3 MiB | 53.5 MiB |
| Home idle | GPUI | 0.0% | 0.0% | 0.0% | 0.0% | 115.2 MiB | 115.3 MiB |
| Home idle | GPUI minus Tauri | 0.0 pp | 0.0 pp | unavailable | unavailable | +61.9 MiB | +61.8 MiB |
| Spotify, paused track | Tauri | 1.6% | 2.0% | 11.5% | 12.0% | 486.4 MiB | 486.7 MiB |
| Spotify, paused track | GPUI | 0.0% | 1.0% | 0.0% | 0.0% | 117.2 MiB | 117.3 MiB |
| Spotify, paused track | GPUI minus Tauri | -1.6 pp | -1.0 pp | -11.5 pp | -12.0 pp | -369.2 MiB | -369.4 MiB |

The active run used the installed Tauri build dated 2026-10-26 and the GPUI
release build from this branch. It shows a smaller GPUI process tree on that
workload, but it does not prove a general performance gain. GPUI still lacks
Tauri's WebGL scene effects, so GPU work is not equivalent. The Home sample
also shows higher idle RAM for GPUI. Tauri GPU counters were unavailable in the
Home sample, and CPU is rounded to one decimal place.

Both reports include capture conditions and generated tables:
[Home idle](../artifacts/performance-home-comparison.html) ·
[Active Spotify](../artifacts/performance-spotify-comparison.html).
The [sampler](../scripts/compare-desktop-performance.ps1) supports separate
release launches and attachment to two already-running process trees. For a
reproducible comparison, show both apps the same page, data, window size, and
playback state before attaching.
