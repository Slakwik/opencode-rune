# Runs cargo for `package.ps1 -Cargo` with `--release` mapped to `--profile release-quick`: the
# release optimisation without fat LTO (16 codegen units instead of one), so a Windows build fits
# a small machine in minutes rather than hours. Everything else passes through untouched (no
# `param` block: cargo's `-p` and friends must not bind to PowerShell parameters). The package
# scripts read the app from `target/<triple>/release`, so a junction there points at the
# `release-quick` output.
#
#   pwsh apps/installer/scripts/package.ps1 -Out dist -Profile release -Cargo "pwsh -NoProfile -File apps/desktop/scripts/cargo-release-quick.ps1"
$ErrorActionPreference = 'Stop'
$fixed = @()
$triple = $null
$rest = @($args)
for ($i = 0; $i -lt $rest.Count; $i++) {
    $a = [string] $rest[$i]
    if ($a -eq '--release') { $fixed += @('--profile', 'release-quick') }
    else {
        $fixed += $a
        if ($a -eq '--target' -and $i + 1 -lt $rest.Count) { $i++; $triple = [string] $rest[$i]; $fixed += $triple }
    }
}
& cargo @fixed
$code = $LASTEXITCODE
if ($code -eq 0) {
    $targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path (Get-Location) 'target' }
    $base = if ($triple) { Join-Path $targetDir $triple } else { $targetDir }
    $quick = Join-Path $base 'release-quick'
    $release = Join-Path $base 'release'
    if ((Test-Path $quick) -and -not (Test-Path $release)) {
        New-Item -ItemType Junction -Path $release -Target $quick | Out-Null
    }
}
exit $code