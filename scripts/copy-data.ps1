# A new version starts with the data of the last one. Called by package.ps1:
#   copy-data.ps1 -From <old spyglass-data> -To <new spyglass-data>
# Work that waits or runs stays with the old copy. The downloaded models and engines are gigabytes,
# so they are moved, with one rename, and only when nothing runs from the old copy.
param([Parameter(Mandatory)][string]$From, [Parameter(Mandatory)][string]$To)
$ErrorActionPreference = 'Stop'
$From = (Resolve-Path -LiteralPath $From).Path
New-Item -ItemType Directory -Force $To | Out-Null

Get-ChildItem -LiteralPath $From -Force | Where-Object Name -ne 'ai' | Copy-Item -Destination $To -Recurse -Force
# Only of use to the copy that is running.
Get-ChildItem -LiteralPath $To -File -Force | Where-Object Extension -in '.contact', '.lock' | Remove-Item -Confirm:$false

$ai = Join-Path $From 'ai'
if (-not (Test-Path -LiteralPath $ai)) { return }
$new = Join-Path $To 'ai'
New-Item -ItemType Directory -Force $new | Out-Null
Get-ChildItem -LiteralPath $ai -Force |
    Where-Object { $_.Name -notin 'engines', 'queue', 'running', 'cancel', 'status.json' -and $_.Extension -ne '.lock' } |
    Copy-Item -Destination $new -Recurse -Force

$engines = Join-Path $ai 'engines'
if (-not (Test-Path -LiteralPath $engines)) { return }
# The programs of the old copy, and the engines that they started.
$old = (Split-Path $From -Parent) + '\'
$running = Get-Process -ErrorAction Ignore |
    Where-Object { $_.Path -and $_.Path.StartsWith($old, [StringComparison]::OrdinalIgnoreCase) }
if ($running) {
    "The downloaded models stay in $engines, because Spyglass runs from $old"
    return
}
try {
    Move-Item -LiteralPath $engines -Destination (Join-Path $new 'engines')
    "Downloaded models moved from $engines"
} catch {
    "The downloaded models stay in $engines ($($_.Exception.Message))"
}
