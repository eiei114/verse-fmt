# Parity with verse-lint

`verse-fmt` and `verse-lint` are a pair. This document states this repository's
side of that obligation.

## Parity

- This repository produces the corpus (`tests/fixtures/corpus.json`) and the
  formatter binary.
- `verse-lint` owns and runs the paired harness (`scripts/verify-pair.py` in that
  repository). There is deliberately no pair harness here: a second copy would be
  a second source of truth.
- `parity.json` at this repository's root is the authoritative declaration of what
  the pair expects from this side: the shared toolchain contract version, the
  corpus path, the corpus SHA-256, the golden count, the refusal count and the
  grammar base revision the corpus is valid against.
- A grammar or corpus change requires updating `parity.json` here **and** the
  linter's own `parity.json` in the same change. The two declarations must agree
  once both land; the linter's copy follows this one.
- The formatter must never gain a runtime dependency on the linter, and the linter
  must never gain one on the formatter binary. Neither repository carries a
  submodule or a CI checkout of the other, and CI does not run the paired harness.
- The pinned contract version is shared and must move in both repositories
  together (see `cli.md` and `tests/contract-version.rs`).

The corpus the declaration describes, checked against the fixture by
`tests/docs-drift.rs`:

Corpus counts: 151 cases total, 121 golden and 30 refusal.

## The check

`scripts/verify-parity.ps1` validates `parity.json` against reality and is run by
`scripts/verify.ps1`. It needs no linter binary, no linter checkout and no
network access. It fails, naming the field, when:

- a field is missing, unexpected or malformed;
- the SHA-256 of `corpusPath` differs from `corpusSha256`;
- the golden or refusal count of the corpus differs from the declared one (a
  refusal is a case with `"reject": true`);
- `contractVersion` differs from `tests/fixtures/contract-pair.json` or from the
  sentence in `docs/cli.md`, the two sources `tests/contract-version.rs` compares;
- `formatterGrammarBaseRevision` is neither the revision recorded in
  `vendor/tree-sitter-verse/upstream.md` nor an ancestor of `HEAD`.

It does not claim convergence: only the linter's paired run proves that.

### Invocation

Both commands are run from a PowerShell 7 session in this repository's
checkout. The second one also needs Windows x64 and the linter checked out
beside this repository at `..\verse-lint`; it refuses both checkouts when
either has uncommitted changes, so run it on a clean tree.

The declaration check above, on its own:

```powershell
pwsh -NoProfile -File scripts/verify-parity.ps1
```

It passes with exit code `0` and one stdout line that begins `Parity
declaration verified:` and ends `Convergence with verse-lint is not claimed;
verse-lint owns the paired harness.` It fails with exit code `1` and one stderr
line, `parity: <field>: <reason>`, naming the field that drifted.

The paired convergence check is the linter's harness, run from here against that
sibling path. Each `cargo` invocation builds with the channel its own
`rust-toolchain.toml` pins. Do not set `RUSTUP_TOOLCHAIN` to another channel:
the pair contract assumes both binaries came from those pins, and the report
records the hashes of the binaries a run actually used rather than checking
them.

```powershell
cargo build --release --locked --target x86_64-pc-windows-msvc
Push-Location ..\verse-lint
cargo build --release --locked --target x86_64-pc-windows-msvc
Pop-Location
python ..\verse-lint\scripts\verify-pair.py `
  --formatter .\target\x86_64-pc-windows-msvc\release\verse-fmt.exe `
  --corpus .\tests\fixtures\corpus.json `
  --output "$env:TEMP\verse-pair-report.json"
```

The report stays outside both checkouts, so a verification run leaves them
clean. `--update-pin`, which rewrites the linter's `parity.json` from a complete
successful run, is that repository's procedure and is documented there.

The paired run passes with exit code `0`, a stdout JSON summary whose
`cases_passed` equals its `cases_total`, and the full per-case report,
`case_results` included, at `--output`. It fails with exit code `1` and one
stderr line naming the cause: `paired convergence failed: <case-id>: <reason>`
when a case did not converge, `formatter corpus revision/hash mismatch:
<observed> (parity.json declares <declared>)` when the two declarations disagree
about the corpus, `paired verification requires clean formatter checkout:
<path>` or `paired verification requires clean linter checkout: <path>` on a
dirty tree, or `missing built linter binary: <path>` when the sibling release
build is absent. It also fails with exit code `1`, naming the item, when the
linter's `parity.json` is missing or malformed, or when its declared golden
count disagrees with the corpus. A missing or malformed argument exits `2` with
the harness usage instead.

A refusal or a mismatch is not a release blocker only when
`docs/grammar-coverage.md` documents it: that table records the forms this
formatter refuses, the diagnostic each one produces and the test that pins it,
so a refusal it lists is expected behaviour rather than a divergence between the
pair. A refusal or a mismatch the table does not document blocks the release
gate in `README.md`.

## Asymmetry with the linter's declaration

The field names `corpusSha256`, `goldenCaseCount` and `formatterGrammarBaseRevision`
are identical in both files and must hold the same values. The two declarations
differ on purpose:

- `contractVersion`, `corpusPath`, `refusalCaseCount` and `schemaVersion` exist
  only here, because this side produces the corpus.
- `lastVerifiedFormatterRevision` and `lastVerifiedLinterRevision` exist only in
  the linter, because they record the outcome of a paired run, which only the
  linter performs.
