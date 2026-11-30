# GPUI migration resource comparison

This simultaneous Windows process-tree sample was captured on 2026-11-30 at
12:37 +01:00. The current GPUI release and installed Tauri build were open on
their Home pages with the same paused Windows media session. The GPUI playback
waveform was idle. The sampler used a 10-second warmup and 30 one-second
samples, attaching to Tauri PID 30208 and GPUI PID 34488. Tauri was the
installed build dated 2026-10-26; GPUI was built from the current
`feat/gpui-migration` source.

| Scenario | Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Home, paused media | Tauri | 6.8% | 7.0% | 9.6% | 18.0% | 429.4 MiB | 430.3 MiB |
| Home, paused media | GPUI | 0.0% | 0.0% | 0.9% | 1.0% | 120.9 MiB | 121.3 MiB |
| GPUI minus Tauri | — | -6.8 pp | -7.0 pp | -8.7 pp | -17.0 pp | -308.5 MiB | -309.0 MiB |

The [HTML report](../artifacts/performance-home-comparison.html) records the
same capture time, process IDs, readings, and workload note.

Measurements include each app's process tree; Tauri includes WebView2 child
processes. CPU is normalized by logical processor count. GPU values are
driver-dependent summed engine utilization, capped at 100%. Working-set sums
may count shared pages more than once. One-second samples can miss brief spikes
and short-lived children. The windows were visible concurrently. This is a
specific paused-media workload comparison; it does not measure active playback
waveform animation or isolate framework cost, and it does not prove a general
performance gain.
