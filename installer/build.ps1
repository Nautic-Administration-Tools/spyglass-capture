# Makes the installer from a folder with the finished programs. scripts\package.ps1 calls this.
param([Parameter(Mandatory)][string]$Files, [Parameter(Mandatory)][string]$Version, [Parameter(Mandatory)][string]$Output)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
if (Test-Path $Output) { Remove-Item "$Output\Spyglass-Capture-Setup.exe", "$Output\Spyglass-Capture-Portable.zip", "$Output\SHA256SUMS.txt" -ErrorAction Ignore -Confirm:$false }
New-Item -ItemType Directory -Force $Output | Out-Null

$tools = Join-Path $root 'target\inno-7.1.1'
if (-not (Test-Path "$tools\tools\ISCC.exe")) {
    New-Item -ItemType Directory -Force (Split-Path $tools) | Out-Null
    $zip = "$tools.zip"
    Invoke-WebRequest https://www.nuget.org/api/v2/package/Tools.InnoSetup/7.1.1 -OutFile $zip
    if ((Get-FileHash $zip).Hash -ne '116CC1548C861F2F9BB9AEF9B3017ED834E49804B6435853A8B6BA2E8F76BA67') { throw 'Inno Setup has another checksum' }
    Expand-Archive $zip $tools -Force
}
$numbers = ($Version -replace '-.*') + '.0'
& "$tools\tools\ISCC.exe" /Qp "/DVersion=$Version" "/DNumbers=$numbers" "/DFiles=$Files" "/DOutput=$Output" "$PSScriptRoot\spyglass.iss"
if ($LASTEXITCODE) { throw 'The installer was not made' }
