# Security policy

## Scope

verse-fmt is a local CLI that parses and formats Verse source files (or stdin).
It makes no network requests, collects no telemetry and never sends file
contents anywhere. The pinned tree-sitter grammar vendored under
`vendor/tree-sitter-verse/` is the only third-party code vendored into the
build; Rust dependencies are resolved from `Cargo.lock`.

In scope: the formatter CLI, its configuration handling, its write-safety
guards and the vendored grammar/scanner as used by this tool.

## Reporting a vulnerability

Please report privately through GitHub's "Report a vulnerability" flow at
<https://github.com/eiei114/verse-fmt/security/advisories/new>. Do not open a
public issue for a suspected vulnerability. Include the commit or version, the
exact command line and a minimal input that reproduces the problem. This is an
unreleased alpha maintained on a best-effort basis; there is no response SLA.

## Out of scope

- UEFN and other Epic Games tooling; report those to Epic.
- The private reference corpus used by the maintainer; it is not part of this
  repository.
- Anything requiring an Epic account or Epic services.
