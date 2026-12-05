# Architecture and scope

The shared Rust library returns typed local entries and bounded reports; the CLI is a thin adapter. No network interface; a narrow Linux-only copy-new write primitive is described separately in SCOPED-COPY.md. The initial provider is local OS filesystem metadata, not an authenticated capability sandbox. Non-UTF-8 filenames retained as OS strings; search case-folding is ASCII only. Enumeration order is filesystem-dependent if capped, and scan/depth/entry limits or skipped errors are reported explicitly. Hidden detection is dot-prefix based. No symlink traversal for discovered directory entries, but concurrent replacement or symlinks in ancestor path components can escape the apparent tree. Do not use this as remote authorization. Later remote providers require descriptor-relative root enforcement and independent adversarial testing. No arbitrary shell or AI access.

Future components: operation journal, safe no-clobber publishing and recovery, provider adapters, native UI, scoped gateway and qualified integrations. Before admitting external dependencies record exact versions, SPDX, provenance, advisories, privilege and interoperability. No third-party source copied; Rust standard library plus pinned Rustix for scoped Linux copy. Target Qt Quick 6.12.0 under GC UI; no runtime evidence yet.

The v1 read-only provider interface now delegates scoped discovery to one explicitly selected Linux root. Capability negotiation reports supported and missing requirements, not authority or runtime success; copy/journal operations remain separate. See PROVIDERS.md.

The local Linux in-process grant registry now binds trusted principal/provider/grant labels, scopes discovery requests and enforces expiry, revocation, hidden policy and per-request limits. No authentication, transport or remote authorization qualification. See ACCESS.md.

The development gateway JSON boundary decodes strict bounded requests and serializes authorized metadata responses in-process; see GATEWAY-CONTRACT.md. Transport, authentication and service lifecycle remain unimplemented.

The isolated gateway reader requires a bounded framed body and trusted current session/target checks before discovery and after encoding; see TRANSPORT-BOUNDARY.md. No actual network or identity provider integration.

The browser-compatible discovery SDK validates compact v1 response serialization, originating request scope and display-safe filename labels. It has no transport or authentication. See CLIENT-SDK.md.

The web workspace is a synthetic-only UI backed by the existing client SDK; no transport or real filesystem access. See WEB-WORKSPACE.md.
