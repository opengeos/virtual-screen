# Virtual Screen

Virtual Screen is a Tauri desktop app for using an iPad browser as a KDE Linux second-screen client.

## Current MVP

- React and Tauri control panel with QR pairing.
- Local Rust server with `/health`, `/client/:token`, and `/signal/:token`.
- One-time token pairing with automatic expiry.
- KDE X11 and KDE Wayland compatibility detection.
- GStreamer capability checks for `webrtcbin`, H.264, and VP8.
- Browser viewer page for iPad Safari.
- Authenticated MJPEG streaming for KDE X11 capture through the browser viewer.
- GStreamer pipeline planning for the selected resolution and codec.

Automatic virtual display creation is guided unless XRandR exposes a renderable virtual output. XRandR monitor objects without a backing output are not enough for this app because X11 may expose a black framebuffer region instead of pixels from moved windows.

## Development

Install the JavaScript and Rust toolchains before starting Tauri. The Tauri CLI shells out to
`cargo`, so make sure Cargo is available in the same terminal where you run `pnpm dev`:

```bash
command -v cargo
```

If `pnpm dev` fails with `failed to run 'cargo metadata' ... No such file or directory (os error 2)`,
Cargo is installed but not on your shell `PATH`. Load Rust's environment file:

```bash
source "$HOME/.cargo/env"
```

For zsh, make that permanent by adding this line to `~/.zshrc`:

```bash
. "$HOME/.cargo/env"
```

You can append it from the terminal with:

```bash
printf '\n. "$HOME/.cargo/env"\n' >> ~/.zshrc
source ~/.zshrc
```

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
