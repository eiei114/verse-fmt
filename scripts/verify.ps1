#Requires -Version 7
# Works in a fresh PowerShell shell. Leaves build artifacts for further inspection.
# PowerShell 7 is required, not merely recommended: verify-json.ps1 uses
# ProcessStartInfo.ArgumentList and Test-Json -SchemaFile, which Windows
# PowerShell 5.1 lacks. Declaring it here fails immediately on 5.1 instead of
# after the whole Rust build.
# Python 3.9 or later (`python` on PATH) is also required: the helper-script unit
# tests in tests/test_package.py and tests/test_benchmark.py run at the end, and a
# missing python fails verification instead of skipping them.
$ErrorActionPreference = 'Stop'
$saved = @{ Path = $env:Path; RUSTUP_TOOLCHAIN = $env:RUSTUP_TOOLCHAIN; RUSTC = $env:RUSTC; RUSTDOC = $env:RUSTDOC }
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    & "$PSScriptRoot/verify-grammar.ps1"
    # Corpus or grammar drift must fail here, not only in verse-lint's paired run.
    pwsh -NoProfile -File "$PSScriptRoot/verify-parity.ps1"
    if ($LASTEXITCODE -ne 0) { throw 'Parity declaration drifted from the corpus, contract version or grammar base' }
    $match = Select-String -Path rust-toolchain.toml -Pattern '^channel\s*=\s*"([^"]+)"'
    if (-not $match) { throw 'No pinned Rust channel found' }
    $channel = $match.Matches[0].Groups[1].Value
    $installed = @(rustup toolchain list)
    if ($LASTEXITCODE -ne 0) { throw 'rustup unavailable' }
    if (-not ($installed | Where-Object { $_.StartsWith("$channel-") })) {
        rustup toolchain install $channel --profile minimal
        if ($LASTEXITCODE -ne 0) { throw 'Cannot install pinned toolchain' }
    }
    rustup component add --toolchain $channel rustfmt clippy
    if ($LASTEXITCODE -ne 0) { throw 'Pinned Rust components unavailable' }
    $rustc = (rustup which --toolchain $channel rustc)
    if ($LASTEXITCODE -ne 0) { throw 'Cannot resolve pinned compiler' }
    $bin = Split-Path -Parent $rustc.Trim()
    # mise/direct Rust installations may precede rustup proxies on PATH.
    $env:Path = $bin + [IO.Path]::PathSeparator + $saved.Path
    $env:RUSTUP_TOOLCHAIN = $channel
    $env:RUSTC = Join-Path $bin 'rustc.exe'
    $env:RUSTDOC = Join-Path $bin 'rustdoc.exe'
    rustc --version --verbose
    if ($LASTEXITCODE -ne 0) { throw 'Rust toolchain unavailable' }
    cargo fmt --all -- --check
    if ($LASTEXITCODE -ne 0) { throw 'cargo fmt failed' }
    cargo clippy --all-targets --locked -- -D warnings
    if ($LASTEXITCODE -ne 0) { throw 'cargo clippy failed' }
    cargo test --locked
    if ($LASTEXITCODE -ne 0) { throw 'cargo test failed' }
    cargo build --release --locked --target x86_64-pc-windows-msvc
    if ($LASTEXITCODE -ne 0) { throw 'Windows release build failed' }
    & "$PSScriptRoot/verify-json.ps1"
    if ($LASTEXITCODE -ne 0) { throw 'JSON report contract failed' }
    # Helper-script regressions must fail the one command CI runs, not land green.
    if (-not (Get-Command python -ErrorAction SilentlyContinue)) {
        throw 'python 3.9+ is a prerequisite: install Python 3.9 or later and put python on PATH so the helper-script unit tests (tests/test_package.py, tests/test_benchmark.py) can run'
    }
    & python -X utf8 -m unittest discover -s tests -p 'test_*.py' -v
    if ($LASTEXITCODE -ne 0) { throw 'Helper-script unit tests failed' }
    Write-Output 'Verification passed (UEFN acceptance is a separate gate).'
} finally {
    foreach ($key in $saved.Keys) { [Environment]::SetEnvironmentVariable($key, $saved[$key], 'Process') }
    Pop-Location
}
