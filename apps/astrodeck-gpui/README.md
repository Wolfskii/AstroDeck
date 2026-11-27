# AstroDeck GPUI experiment

This is an early standalone GPUI window, not a replacement for AstroDeck. It
currently shows a clock, a basic weather forecast, and a system statistics view. On Windows it reads
the existing clock foreground and custom background colors without writing
preferences. On Windows it can start in the tray, reopen on left-click, and
hide there when the window is closed. It does not yet connect to plugins or
services other than weather. Weather uses the existing GeoJS and Open-Meteo
providers, but the browser geolocation fallback, weather icons, and animated
backgrounds are not yet ported. Its appearance is not yet a
match for the Tauri app. Keep using the existing app for normal operation.

Run with `cargo run --manifest-path apps/astrodeck-gpui/Cargo.toml` from the
repository root. Do not use it for performance comparisons until it implements
equivalent functionality and visuals.
