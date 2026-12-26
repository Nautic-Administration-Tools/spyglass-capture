# Builds the portable Windows package and the installer in dist\. Changes nothing outside target\ and dist\.
# People use the program from dist\, so its settings and history (spyglass-data) are never removed,
# and never get into the zip. A new version starts with a copy of the data of the last one.
#
# A release that gets signed runs the steps one by one, and the signing happens in between:
# Programs makes target\package, Installer packs it into the installer, Finish makes the zip and the checksums.
param([int]$Jobs = 6, [ValidateSet('All', 'Programs', 'Installer', 'Finish')][string]$Step = 'All')
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
$version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value

$name = "Spyglass-Capture-$version-Windows"
$dist = Join-Path $root 'dist'
$release = Join-Path $dist 'release'
$ready = Join-Path $dist $name
$folder = Join-Path $root "target\package\$name"
$running = Get-Process spyglass, spyglass-studio, spyglass-recorder, spyglass-plugin-worker, spyglass-ai, llama-server -ErrorAction Ignore |
    Where-Object { $_.Path -and $_.Path.StartsWith($ready + '\') }
if ($running) { throw "Quit Spyglass first: it runs from $ready" }

if ($Step -in 'All', 'Programs') {
    # The programs start on a Windows without extra runtimes, and do not hold the path of the build folder
    # with your user name.
    $env:CARGO_ENCODED_RUSTFLAGS = '-Ctarget-feature=+crt-static', "--remap-path-prefix=$HOME=~",
        "--remap-path-prefix=$root=spyglass" -join [char]0x1f
    # One at a time: a build of the whole workspace would also give the resident SQLite.
    $builds = @(
        @('spyglass-resident', 'small'),
        @('spyglass-app', 'small'),
        @('spyglass-recorder', 'small'),
        @('spyglass-ai', 'small'),
        @('spyglass-plugin-worker', 'release')
    )
    foreach ($build in $builds) {
        cargo build --profile $build[1] --locked -j $Jobs -p $build[0]
        if ($LASTEXITCODE) { throw "Building $($build[0]) failed" }
    }

    if (Test-Path $folder) { Remove-Item $folder -Recurse -Force -Confirm:$false }
    New-Item -ItemType Directory $folder | Out-Null
    Copy-Item target\small\spyglass.exe, target\small\spyglass-recorder.exe, target\small\spyglass-ai.exe $folder
    Copy-Item target\small\spyglass-studio.exe, target\release\spyglass-plugin-worker.exe, LICENSE, docs\user-guide.md, docs\ai-files.md, docs\agents.md, docs\third-party.md $folder
    & scripts\help.ps1 -Output "$folder\help.html"
    $latin = [Text.Encoding]::Latin1
    $me = $latin.GetString([Text.Encoding]::UTF8.GetBytes($HOME))
    foreach ($program in Get-ChildItem $folder -Filter *.exe) {
        $text = $latin.GetString([IO.File]::ReadAllBytes($program.FullName))
        if ($text.IndexOf($me, [StringComparison]::OrdinalIgnoreCase) -ge 0) { throw "$($program.Name) contains $HOME" }
        if ($text -match '(?i)vcruntime\d+\.dll') { throw "$($program.Name) needs $($Matches[0]), which a new Windows does not have" }
    }
    python scripts\licences.py "$folder\library-licences.txt"
    if ($LASTEXITCODE) { throw 'Collecting the licences failed' }
}

if ($Step -in 'All', 'Installer') {
    # An installed copy keeps its settings in the user profile.
    Remove-Item "$folder\portable.txt" -ErrorAction Ignore -Confirm:$false
    & installer\build.ps1 -Files $folder -Version $version -Output $release
}
if ($Step -notin 'All', 'Finish') { return }

# Beside this file, Spyglass keeps its settings in the program folder. Delete it to use the user profile.
Set-Content "$folder\portable.txt" 'Spyglass keeps its settings and history beside this file.'

New-Item -ItemType Directory -Force $ready | Out-Null
$zip = "$ready.zip"
Compress-Archive -Path $folder -DestinationPath $zip -Force
# The files of a release have the same names every time, so links to them keep working.
Copy-Item $zip "$release\Spyglass-Capture-Portable.zip"
$sums = Get-ChildItem $release -File | ForEach-Object { "$((Get-FileHash $_.FullName).Hash.ToLower())  $($_.Name)" }
[IO.File]::WriteAllText("$release\SHA256SUMS.txt", ($sums -join "`n") + "`n")
Copy-Item "$folder\*" $ready -Force
$data = Join-Path $ready 'spyglass-data'
if (-not (Test-Path $data)) {
    $last = Get-ChildItem $dist -Directory | ForEach-Object { Join-Path $_.FullName 'spyglass-data' } |
        Where-Object { Test-Path $_ } | Get-Item | Sort-Object LastWriteTime | Select-Object -Last 1
    if ($last) {
        & scripts\copy-data.ps1 -From $last.FullName -To $data
        "Settings and history copied from $($last.FullName)"
    }
}
Get-ChildItem $folder, $release | Select-Object Name, @{ n = 'MB'; e = { [math]::Round($_.Length / 1MB, 2) } } | Format-Table -AutoSize
