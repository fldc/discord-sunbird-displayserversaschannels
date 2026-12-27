<img src="assets/icon.svg" width="64" height="64" alt="">

# Display Servers as Channels (Discord Sunbird)

A Rust [Sunbird](https://github.com/sunbird-tools/sunbird) plugin for Discord Phoenix that displays servers, folders, and rail controls as named channel-like rows in the native server sidebar (inspired by [vencord-displayserversaschannels](https://github.com/fldc/vencord-displayserversaschannels)).

## Features & Settings

All four settings from the original plugin are exposed in Sunbird's plugin settings and update live:

- **`serverListWidth`** (`80`–`480` px, default `240`): Width of the server list sidebar.
- **`serverElementHeight`** (`16`–`80` px, default `32`): Height of each server/folder row.
- **`showGuildIcon`** (default `true`): Show or hide server icons next to server names.
- **`showGuildBadge`** (default `true`): Show verified (`✓`), partnered (`∞`), and boosted (`♦`) badges.

Native Phoenix behavior is preserved: clicking, right-click context menus, folder expand/collapse, unread indicators, selection pills, muted server dimming, drag/focus handling, and live theme colors. Disabling the plugin restores the default icon rail cleanly.

## Architecture

Phoenix renders native GPUI elements rather than a browser DOM, and Sunbird's current plugin API cannot relabel individual server rows on its own. This repository contains two parts:

1. **Rust WASM plugin** ([src/](src/), [pack/](pack/)): Reads guild names, features/boost badges, mute states, DM names, and Phoenix's binary `PreloadedUserSettings` folder names from Phoenix's local SQLite cache, subscribes to Discord gateway updates (with debouncing), and publishes immutable snapshots via `tweaks::take("named-servers:...")`.
2. **Sunbird desktop runtime extension** ([runtime/named_servers.rs](runtime/named_servers.rs) and [runtime/sunbird.patch](runtime/sunbird.patch)): Extends `phoenix-runtime-desktop` to widen the rail and render named rows directly inside Phoenix's virtual server list without touching Discord's binary.

## Building

### 1. Build the WASM plugin

Requires Rust with the `wasm32-unknown-unknown` target:

```bash
./build.sh
```

This produces `target/display-servers-as-channels.wasm`.

Run unit tests with:

```bash
cargo test --locked
```

### 2. Build the matching Sunbird runtime

Apply the runtime extension to a checkout of Sunbird (`836e0fd0b1f9fcd0f60eaea05a55f3182291bada`):

```bash
git -C /path/to/sunbird apply /path/to/this-repo/runtime/sunbird.patch
cp runtime/named_servers.rs /path/to/sunbird/crates/runtime-desktop/src/elements/named_servers.rs
cargo build --manifest-path /path/to/sunbird/Cargo.toml --locked --release -p phoenix-loader
```

### 3. Try it without modifying your installed client

Copy `target/display-servers-as-channels.wasm` into your Sunbird plugins directory (`~/.config/sunbird/plugins/` or `$LIBDISCORD_DATA_DIR/sunbird/plugins/`) and launch Discord Phoenix with `LD_PRELOAD` pointing at your built `libphoenix.so`:

```bash
LD_PRELOAD=/path/to/libphoenix.so /opt/discord-phoenix/usr/bin/discord-phoenix
```
