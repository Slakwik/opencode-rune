# Runs cargo for `package.ps1 -Cargo` with `--release` mapped to `--profile release-quick`: the
# release optimisation without fat LTO (16 codegen units instead of one), so a Windows build fits
# a small machine in minutes rather than hours. Everything else passes through. The package
# scripts read the app from `target/<triple>/release`, so the junction there points at the
# `release-quick` output.
#
#   pwsh apps/installer/scripts/package.ps1 -Out dist -Profile release -Cargo "pwsh -NoProfile -File apps/desktop/scripts/cargo-release-quick.ps1"
param([Parameter(ValueFromRemainingArguments = $true)][string[]] $Rest)
$ErrorActionPreference = 'Stop'
$fixed = @()
$triple = $null
for ($i = 0; $i -lt $Rest.Count; $i++) {
    $a = $Rest[$i]
    if ($a -eq '--release') { $fixed += @('--profile', 'release-quick') }
    else {
        $fixed += $a
        if ($a -eq '--target' -and $i + 1 -lt $Rest.Count) { $i++; $triple = $Rest[$i]; $fixed += $triple }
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