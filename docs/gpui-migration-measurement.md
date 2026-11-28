# GPUI migration resource comparison

This Windows process-tree sample compares Tauri and GPUI while both show Home
with the same paused system-media track (`Clockwerk 7.42` by AdmiralBulldog)
and Overcast conditions for Gothenburg. Both windows were visible at 1920×667
and 96 DPI. The displayed temperature rounded to 1°C in Tauri and 0°C in GPUI.
CPU and working-set RAM include each app's process tree; GPU is summed from
Windows GPU-engine counters.

| Scenario | Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Home, paused system media | Tauri | 1.8% | 2.0% | 11.3% | 19.0% | 484.8 MiB | 487.8 MiB |
| Home, paused system media | GPUI | 0.1% | 1.0% | 0.0% | 1.0% | 114.6 MiB | 115.0 MiB |
| GPUI minus Tauri | — | -1.7 pp | -1.0 pp | -11.3 pp | -18.0 pp | -370.2 MiB | -372.8 MiB |

Captured 2026-11-28 at 23:26 +01:00 with a 10-second warmup and 30 one-second
samples. Tauri was the installed build dated 2026-10-26 (PID 30256). GPUI was
release commit `54bbab7` (PID 31532). The [HTML report](../artifacts/performance-home-comparison.html)
records the capture time, process IDs, and formatted table. The earlier Spotify
sample is archived in [its report](../artifacts/performance-spotify-comparison.html).

This run showed lower observed CPU, GPU, and memory use for the GPUI process
tree. It does not establish a general performance gain. GPUI still does not
reproduce Tauri's animated WebGL scene effects, so GPU work is not visually
equivalent. The Tauri process tree includes its WebView2 child processes; GPUI
is a native process. Both differences are part of the application footprint
being measured.

CPU is normalized by logical processor count and rounded to one decimal place;
0.0% does not mean no work occurred. GPU values are driver-dependent and summed
across engines, capped at 100%. Working-set sums can count shared pages more
than once. One-second samples can miss brief spikes and short-lived children.

The [sampler](../scripts/compare-desktop-performance.ps1) can attach to two
already-running process trees. For a meaningful comparison, show the same page,
track, playback state, window size, and DPI in both apps before sampling.
