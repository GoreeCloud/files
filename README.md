# GoreeCloud Files

**My files. My devices. My control.**

Native, privacy-first file management for the GoreeCloud ecosystem. This repository is an early development foundation, not a released file manager.

## Developer foundation

Rust workspace with a read-only local discovery library and CLI. The Linux-only scoped copy prototype uses pinned Rustix. Build using Rust 1.85 or later:

```sh
cargo test --workspace --locked --offline
cargo run --locked --offline -p gc-files -- --help
cargo run --locked --offline -p gc-files -- list ./core
cargo run --locked --offline -p gc-files -- search ./core discovery
```

Linux-only scoped browsing: gc-files scoped-list ROOT . and gc-files scoped-inspect ROOT RELATIVE use descriptor-relative metadata lookup, no symlink traversal, no mount crossing beneath the selected root, bounded immediate listing and relative output. Linux scoped recursive filename search: gc-files scoped-search ROOT . QUERY with global bounds and no symlink descent. See [scoped browsing](docs/SCOPED-BROWSE.md). This is not a remote authorization boundary.

Listing, inspection and bounded recursive filename search do not modify source files. Hidden entries excluded by default, child symlinks not followed; filesystem changes may race path-based reads. This is not a security boundary for hostile or remotely accessible directories. No content indexing, general mutating operations, live network gateway, production integrations or packages yet. See [architecture](docs/ARCHITECTURE.md) and [security](SECURITY.md).

Linux developer-only, unjournaled: `gc-files copy-new <root> <source-relative> <new-name> --apply` copies up to 64 MiB to a new name directly in the explicitly selected root, without replacing existing data. Requires Linux openat2, procfs and O_TMPFILE; see [limitations](docs/SCOPED-COPY.md). Fetch locked dependencies before offline builds. No remote access authorization.

Read-only Linux copy conflict planning: `gc-files copy-plan <root> <source-relative> <new-name>` observes source size and destination occupancy (exit 5 for conflict). No reservation or permission guarantee; apply independently enforces no replacement. See [scoped copy](docs/SCOPED-COPY.md).

Opt-in [private operation journal](docs/OPERATION-JOURNAL.md): `copy-journaled` commits a non-reusable operation intent before copy, records the outcome, and `journal-status` reconciles without replay. Interrupted operations remain uncertain. The read-only Linux journal-list command discovers bounded operation IDs and validated receipt states, reports incomplete or unresolved inventory, and never replays or deletes records.

File Connect development foundation: the local Linux read-only provider and explicit capability negotiation are available through gc-files provider-capabilities ROOT. See [provider contract](docs/PROVIDERS.md). No remote provider or authenticated transport is implemented. The Linux in-process grant registry enforces explicit read-only request policy for a trusted dispatch caller; see [access contract](docs/ACCESS.md).

The in-process bounded [gateway JSON discovery contract](docs/GATEWAY-CONTRACT.md) reuses the grant registry; no authentication or listener is implemented.

The isolated [gateway reader boundary](docs/TRANSPORT-BOUNDARY.md) bounds body reads and requires trusted exact-session verification before and after authorized discovery. No live Identity adapter or listener.

The dependency-free [discovery client SDK](docs/CLIENT-SDK.md) validates requests and responses, preserves byte-safe paths and supports independent synthetic Rust/JavaScript interoperability tests. No live transport.

The [synthetic web workspace](docs/WEB-WORKSPACE.md) supports local preview browsing and search using the shared SDK and pinned GC UI Stable assets. No live files or authentication.

A [native Qt Quick 6.12.0 Linux development preview](docs/NATIVE-LINUX.md) uses the Rust discovery core against synthetic fixtures or an explicitly approved local folder.

Native local management is intended to work independently of any account or server. Web is the optional browser client for explicitly authorized remote roots, not a second filesystem engine or cloud-storage service. Drive owns persistent cloud storage, sharing and revisions. The web preview remains synthetic; the native preview additionally supports explicitly approved read-only folder sessions.

The [local root session lifecycle](docs/LOCAL-ROOT-SESSION.md) is connected to the native selected-folder approval flow in the development preview. Only owner-selected read-only metadata access is supported; no saved permission.

Planned: production native clients, scoped web gateway, professional file operations, previews, storage providers and ecosystem integration.

## License

Original GoreeCloud source in this repository is licensed under GNU GPL version 3 or (at your option) any later version, as described in [LICENSE](LICENSE). Third-party code/assets require separate qualification and notices.
