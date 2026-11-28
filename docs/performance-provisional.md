# GPUI resource sample

Latest Windows process-tree comparison, captured 2026-11-28 at 22:19 +01:00.
Both applications showed the paused Spotify track `Inner Light` by Elderbrook
at 1920×667 and 96 DPI. The windows were visible at the same time on separate
monitors. The run used a 10-second warmup and 30 one-second samples.

| Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Tauri | 2.0% | 3.0% | 4.8% | 14.0% | 446.7 MiB | 447.3 MiB |
| GPUI | 0.0% | 0.0% | 0.0% | 0.0% | 111.6 MiB | 111.9 MiB |
| GPUI minus Tauri | -2.0 pp | -3.0 pp | -4.8 pp | -14.0 pp | -335.1 MiB | -335.4 MiB |

Tauri was the installed build dated 2026-10-26 (PID 30256). GPUI was release
commit `e1b2026` (PID 26944). The [generated HTML report](../artifacts/performance-spotify-comparison.html)
records the sample window and process IDs. This is an observed result for this
run, not a general performance guarantee. GPUI still lacks Tauri's animated
WebGL scene effects, so GPU work is not visually equivalent. The Tauri process
tree includes its WebView2 children; GPUI is a native process.

CPU is normalized by logical processor count and rounded to one decimal place.
GPU counters are driver-dependent and summed across engines, capped at 100%.
Working-set sums may count shared pages more than once. One-second samples can
miss brief spikes and short-lived children. A previous repo Tauri Home sample
was excluded because it opened a blank WebView beside the installed app.

The [sampler](../scripts/compare-desktop-performance.ps1) can attach to two
already-running process trees. For a meaningful comparison, show the same page,
track, playback state, window size, and DPI in both apps before sampling.
