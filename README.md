# Virtual Screen

Virtual Screen is a Tauri desktop app for using an iPad browser as a KDE Linux second-screen client.

## Current MVP

- React and Tauri control panel with QR pairing.
- Local Rust server with `/health`, `/client/:token`, and `/signal/:token`.
- One-time token pairing with automatic expiry.
- KDE X11 and KDE Wayland compatibility detection.
- GStreamer capability checks for `webrtcbin`, H.264, and VP8.
- Browser viewer page for iPad Safari.
- GStreamer pipeline planning for the selected resolution and codec.

The media sender boundary is scaffolded, but the GStreamer `webrtcbin` sender is not attached to the signaling loop yet. The iPad client will pair and report host status, but it will not receive live video until that backend is completed.

## Development

```bash
pnpm install
pnpm dev
```

## Checks

```bash
pnpm lint
pnpm test
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
pre-commit run --all-files
```

## Build

```bash
pnpm tauri build
```

The configured Linux bundles are deb and rpm. On Arch-family systems, the release binary is available at `src-tauri/target/release/virtual-screen` after building.
