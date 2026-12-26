# Stops when one of our programs or the installer is not signed. A test certificate is not trusted by Windows,
# so -Trusted is for a real release. The folders are of the version in Cargo.toml, or given for a test.
param([switch]$Trusted, [string[]]$Files)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
if (-not $Files) {
    $version = [regex]::Match((Get-Content "$root\Cargo.toml" -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
    $Files = 'spyglass', 'spyglass-studio', 'spyglass-recorder', 'spyglass-ai', 'spyglass-plugin-worker' |
        ForEach-Object { "$root\target\package\Spyglass-Capture-$version-Windows\$_.exe" }
    $Files += "$root\dist\release\Spyglass-Capture-Setup.exe"
}
foreach ($file in $Files) {
    $found = Get-AuthenticodeSignature -LiteralPath $file
    $name = Split-Path $file -Leaf
    "$name : $($found.Status), $($found.SignerCertificate.Subject)"
    if (-not $found.SignerCertificate) { throw "$name is not signed" }
    if ($found.Status -eq 'HashMismatch') { throw "$name was changed after it was signed" }
    if ($Trusted -and $found.Status -ne 'Valid') { throw "Windows does not trust the signature of $name" }
}
