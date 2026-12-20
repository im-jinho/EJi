# Refresh the source notice inventory from the locked Windows ARM64 dependency graph.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location (Join-Path $root 'seojae-native')
try {
    $raw = cargo metadata --locked --format-version 1 --filter-platform aarch64-pc-windows-msvc
    if ($LASTEXITCODE -ne 0) { throw 'cargo metadata failed.' }
    $deps = ($raw | ConvertFrom-Json).packages | Where-Object { $_.source } | Sort-Object name,version
    if (!$deps) { throw 'No dependencies found.' }
    $rows = @('crate,version,license,upstream')
    foreach ($p in $deps) {
        if ($p.source -ne 'registry+https://github.com/rust-lang/crates.io-index' -or
            !$p.license -or $p.license -match '[,"\r\n]') {
            throw "Manual license review required for $($p.name)"
        }
        $rows += "$($p.name),$($p.version),$($p.license),https://crates.io/crates/$($p.name)/$($p.version)"
    }
    $file = Join-Path $root 'licenses\rust-dependencies.csv'
    [IO.File]::WriteAllText($file, ($rows -join [char]10) + [char]10, [Text.UTF8Encoding]::new($false))
} finally {
    Pop-Location
}
