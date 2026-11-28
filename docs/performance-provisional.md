# Provisional GPUI resource sample

Windows process-tree comparison captured on 2026-11-28 while Tauri and GPUI
showed the same paused Spotify track (`Inner Light` by Elderbrook), at the same
full-screen size and display. Both apps used the same saved Spotify account.
The run used a 10-second warmup and 30 one-second samples.

| Build | CPU avg | CPU peak | GPU avg | GPU peak | RAM avg | RAM peak |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Tauri | 1.5% | 2.0% | 8.3% | 13.0% | 487.9 MiB | 488.4 MiB |
| GPUI | 0.0% | 1.0% | 0.0% | 0.0% | 108.2 MiB | 108.2 MiB |
| GPUI minus Tauri | -1.5 pp | -1.0 pp | -8.3 pp | -13.0 pp | -379.7 MiB | -380.2 MiB |

Tauri was the installed build dated 2026-10-26; GPUI was release commit
`16486ae`. The [generated HTML report](../artifacts/performance-spotify-comparison.html)
records the capture time and process IDs. This sample shows lower observed
resource use on that run, not a general performance guarantee. GPUI still lacks
Tauri's WebGL scene effects and grain texture, so GPU work is not equivalent.
The Tauri process tree includes WebView2 child processes; GPUI is native.

CPU is normalized by logical processor count and rounded to one decimal place.
Tauri's GPU values were available in this active sample; GPU counters remain
driver-dependent. Process-tree working-set sums can double-count shared pages,
and one-second samples can miss short spikes. A separately launched Home sample
was excluded because the Tauri repo build showed a blank WebView beside the
installed app.

The [sampler](../scripts/compare-desktop-performance.ps1) supports attaching to
two already-running process trees. Place both apps on the same page, display,
data, and playback state before sampling.
