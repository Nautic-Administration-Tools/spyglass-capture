# Makes the pictures of the user guide in screenshots\help. The programs and tests draw them with
# made-up content, without a window, so nothing of a real screen is in them. Look at each picture
# before you commit it. -From takes a folder with pictures that were drawn already.
param([string]$From)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$root = Split-Path $PSScriptRoot -Parent
$to = Join-Path $root 'screenshots\help'
$shots = if ($From) { $From } else { Join-Path ([IO.Path]::GetTempPath()) "spyglass-shots-$PID" }
$before = $env:SPYGLASS_SHOTS, $env:SPYGLASS_DATA_DIR, $env:SPYGLASS_DEMO
New-Item -ItemType Directory -Force $to, $shots | Out-Null
Push-Location $root
try {
    if (-not $From) {
        cargo build -p spyglass-app -p spyglass-resident
        if ($LASTEXITCODE) { throw 'The build failed' }
        $env:SPYGLASS_SHOTS = $shots
        $env:SPYGLASS_DATA_DIR = Join-Path $shots 'data'
        cargo test -p spyglass-app --lib -- picture speakers known_voices text_and_ai tests::left ai::
        if ($LASTEXITCODE) { throw 'The tests that draw failed' }
        $programs = @{ 'spyglass-studio' = 'home'; 'spyglass' = 'overlay', 'panel', 'video' }
        foreach ($program in $programs.Keys) {
            foreach ($view in $programs[$program]) {
                $env:SPYGLASS_DEMO = $view
                & (Join-Path $root "target\debug\$program.exe") | Out-Null
            }
        }
    }
    # Name in the guide, what was drawn, and the part to keep: left, top, width and height.
    $pictures = @(
        , @('home', 'home-all-light')
        , @('capture', 'overlay-light-dragging')
        , @('panel', 'panel-light', 20, 20, 570, 236)
        , @('video', 'video-light', 24, 978, 1050, 462)
        , @('audio', 'audio-choose-light')
        , @('transcript', 'sound-speakers-light')
        , @('speaker', 'speaker-name', 0, 368, 620, 392)
        , @('transcript-only', 'sound-transcript-only-light')
        , @('clean-up', 'sound-clean-up-light', 335, 328, 775, 334)
        , @('sound', 'sound-edited-light')
        , @('text', 'editor-text-light')
        # The upper part shows a folder of the computer that draws this.
        , @('rules', 'rules-light', 0, 255, 1230, 730)
        , @('settings', 'settings-ai-light')
        , @('work', 'work-light')
        , @('editor', 'new-editor-light')
        , @('history', 'history-light')
        , @('share', 'share-first-light')
        , @('voices', 'settings-voices', 0, 45, 720, 190)
    )
    foreach ($one in $pictures) {
        $target = Join-Path $to "$($one[0]).png"
        $drawn = [Drawing.Bitmap]::new((Join-Path $shots "$($one[1]).png"))
        $whole = [Drawing.Rectangle]::new(0, 0, $drawn.Width, $drawn.Height)
        if ($one.Count -gt 2) {
            $part = [Drawing.Rectangle]::new($one[2], $one[3], $one[4], $one[5])
            $whole.Intersect($part)
        }
        $kept = $drawn.Clone($whole, [Drawing.Imaging.PixelFormat]::Format24bppRgb)
        $drawn.Dispose()
        $kept.Save($target, [Drawing.Imaging.ImageFormat]::Png)
        $kept.Dispose()
    }
} finally {
    $env:SPYGLASS_SHOTS, $env:SPYGLASS_DATA_DIR, $env:SPYGLASS_DEMO = $before
    Pop-Location
    if (-not $From) { Remove-Item -Recurse -Force $shots }
}
Get-ChildItem $to | Select-Object Name, Length
