# GPUI resource sample

Latest Windows process-tree comparison, captured 2026-11-28 at 23:26 +01:00.
Both apps showed Home with the same paused system-media track and Overcast
conditions at 1920×667 and 96 DPI. Temperature rounded to 1°C in Tauri and 0°C
in GPUI. The run used a 10-second warmup and 30 one-second samples.

| Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Tauri | 1.8% | 2.0% | 11.3% | 19.0% | 484.8 MiB | 487.8 MiB |
| GPUI | 0.1% | 1.0% | 0.0% | 1.0% | 114.6 MiB | 115.0 MiB |
| GPUI minus Tauri | -1.7 pp | -1.0 pp | -11.3 pp | -18.0 pp | -370.2 MiB | -372.8 MiB |

Tauri was the installed build dated 2026-10-26 (PID 30256). GPUI was release
commit `54bbab7` (PID 31532). The [generated HTML report](../artifacts/performance-home-comparison.html)
records the sample window and process IDs. This is an observed result for this
run, not a general performance guarantee. GPUI does not reproduce Tauri's
animated WebGL scene effects, so GPU work is not visually equivalent. Tauri's
process tree includes its WebView2 children; GPUI is a native process.

CPU is normalized by logical processor count and rounded to one decimal place.
GPU counters are driver-dependent and summed across engines, capped at 100%.
Working-set sums may count shared pages more than once. One-second samples can
miss brief spikes and short-lived children. An earlier Spotify sample with GPUI
commit `e1b2026` is preserved in
the [Spotify report](../artifacts/performance-spotify-comparison.html).

The [sampler](../scripts/compare-desktop-performance.ps1) can attach to two
already-running process trees. For a meaningful comparison, show the same page,
track, playback state, window size, and DPI in both apps before sampling.
