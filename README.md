# Koma Server

Standalone Rust manga server with Suwayomi GraphQL, REST, OPDS, and WebUI wire compatibility and a WebAssembly (`wasm32-wasip2`) extension runtime.

> **Note:** Koma Server is an independent Rust rewrite and is not affiliated with or endorsed by the Suwayomi project.

## Features

- Single native binary with no JVM required
- Compatible with existing Suwayomi WebUI and Suwayomi-compatible clients (GraphQL, REST, OPDS, KOReader sync, `.tachibk` backups, trackers)
- Sandboxed WebAssembly (`wasm32-wasip2`) extension host
- Embedded libSQL / Turso storage with H2 migration support

## Quickstart

### Pre-built Binaries

Download the archive for your platform from [GitHub Releases](https://github.com/koma-reader/koma-server/releases), extract it, and run:

```bash
./koma-server
```

By default, Koma Server listens on `http://0.0.0.0:4567`. You can override settings via `-D` flags or `server.conf`:

```bash
./koma-server -Dsuwayomi.tachidesk.config.server.rootDir=/path/to/data -Dsuwayomi.tachidesk.config.server.port=4567
```

### Docker

```bash
docker run -d \
  --name koma-server \
  -p 4567:4567 \
  -v koma-data:/data \
  ghcr.io/koma-reader/koma-server:edge
```

Or with Docker Compose:

```yaml
services:
  koma-server:
    image: ghcr.io/koma-reader/koma-server:edge
    container_name: koma-server
    ports:
      - "4567:4567"
    volumes:
      - ./data:/data
    restart: unless-stopped
```

### Nix / NixOS

Run directly:

```bash
nix run github:koma-reader/koma-server
```

Or add the flake input to your NixOS configuration and enable `services.koma-server`:

```nix
{
  inputs.koma-server.url = "github:koma-reader/koma-server";

  outputs = { nixpkgs, koma-server, ... }: {
    nixosConfigurations.my-host = nixpkgs.lib.nixosSystem {
      modules = [
        koma-server.nixosModules.default
        {
          services.koma-server = {
            enable = true;
            port = 4567;
          };
        }
      ];
    };
  };
}
```

### Building from Source

Requires Rust (stable, edition 2024):

```bash
cargo build --release --manifest-path app/Cargo.toml --bin koma-server
./target/release/koma-server
```

## Extensions

Koma Server does not bundle any content sources or third-party extension repositories. You can add compatible WebAssembly extension stores from the WebUI under **Settings → Browse → Extension repositories**.

## License

Licensed under the [Mozilla Public License 2.0](LICENSE).
