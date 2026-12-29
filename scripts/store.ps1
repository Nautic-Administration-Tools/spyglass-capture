# Makes the package for the Microsoft Store in dist\store, from the programs that scripts\package.ps1 made.
# It is not signed: the Store does that. Upload it in Partner Center, see docs\store.md.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$root = Split-Path $PSScriptRoot -Parent
$version = [regex]::Match((Get-Content "$root\Cargo.toml" -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
$files = Join-Path $root "target\package\Spyglass-Capture-$version-Windows"
if (-not (Test-Path "$files\spyglass.exe")) { throw 'Run scripts\package.ps1 first' }
$built = (Get-Item "$files\spyglass-studio.exe").VersionInfo.ProductVersion.Trim()
if ($built -ne $version) { throw "The programs are version $built, not $version" }

# The Store refuses a version that starts with 0, and keeps the last number for itself: 0.6.0 becomes 1.6.0.0,
# and 1.0.0 will be 2.0.0.0.
$numbers = ($version -replace '-.*') -split '\.' | ForEach-Object { [int]$_ }
$package = "$($numbers[0] + 1).$($numbers[1]).$($numbers[2]).0"

$kit = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" |
    Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $kit) { throw 'The Windows SDK is not installed' }
$tools = $kit.DirectoryName

$folder = Join-Path $root 'target\store'
if (Test-Path $folder) { Remove-Item $folder -Recurse -Force -Confirm:$false }
New-Item -ItemType Directory "$folder\Assets" | Out-Null
Copy-Item "$files\*" $folder -Exclude portable.txt
$manifest = [IO.File]::ReadAllText("$root\installer\store\AppxManifest.xml").Replace('Version="VERSION"', "Version=`"$package`"")
[IO.File]::WriteAllText("$folder\AppxManifest.xml", $manifest)

# The end of the family name is a hash of the publisher: 13 characters of the first 8 bytes of its SHA-256.
$identity = ([xml]$manifest).Package.Identity
$hash = [Security.Cryptography.SHA256]::HashData([Text.Encoding]::Unicode.GetBytes($identity.Publisher))
$bits = (-join ($hash[0..7] | ForEach-Object { [Convert]::ToString($_, 2).PadLeft(8, '0') })) + '0'
$letters = '0123456789abcdefghjkmnpqrstvwxyz'
$ending = -join (0..12 | ForEach-Object { $letters[[Convert]::ToInt32($bits.Substring($_ * 5, 5), 2)] })
# Tells the programs that they came from the Store. See crates\spyglass-core\src\paths.rs.
[IO.File]::WriteAllText("$folder\store.txt", "$($identity.Name)_$ending")

$drawing = [Drawing.Image]::FromFile("$root\assets\spyglass-256.png")
function Write-Logo([string]$Name, [int]$Width, [int]$Height, [double]$Part) {
    $picture = [Drawing.Bitmap]::new($Width, $Height)
    $canvas = [Drawing.Graphics]::FromImage($picture)
    $canvas.InterpolationMode = 'HighQualityBicubic'
    $canvas.PixelOffsetMode = 'HighQuality'
    $side = [math]::Round($Height * $Part)
    $canvas.DrawImage($drawing, [Drawing.Rectangle]::new(($Width - $side) / 2, ($Height - $side) / 2, $side, $side))
    $canvas.Dispose()
    $picture.Save("$folder\Assets\$Name.png", [Drawing.Imaging.ImageFormat]::Png)
    $picture.Dispose()
}
foreach ($scale in 100, 200) {
    Write-Logo "StoreLogo.scale-$scale" (50 * $scale / 100) (50 * $scale / 100) 1
    Write-Logo "Square44x44Logo.scale-$scale" (44 * $scale / 100) (44 * $scale / 100) 1
    Write-Logo "Square150x150Logo.scale-$scale" (150 * $scale / 100) (150 * $scale / 100) 0.6
    Write-Logo "Wide310x150Logo.scale-$scale" (310 * $scale / 100) (150 * $scale / 100) 0.6
}
foreach ($size in 16, 24, 32, 48, 256) {
    Write-Logo "Square44x44Logo.targetsize-$size" $size $size 1
    Write-Logo "Square44x44Logo.targetsize-${size}_altform-unplated" $size $size 1
}
$drawing.Dispose()

# The list of pictures by size.
$settings = Join-Path $root 'target\store-pri.xml'
& "$tools\makepri.exe" createconfig /cf $settings /dq en-US /pv 10.0.0 /o | Out-Null
if ($LASTEXITCODE) { throw 'makepri failed' }
# One file for all sizes, instead of a package for each.
[xml]$config = Get-Content $settings -Raw
$config.resources.SelectNodes('packaging') | ForEach-Object { [void]$_.ParentNode.RemoveChild($_) }
$config.Save($settings)
& "$tools\makepri.exe" new /pr $folder /cf $settings /mn "$folder\AppxManifest.xml" /of "$folder\resources.pri" /o | Out-Null
if ($LASTEXITCODE) { throw 'makepri failed' }

$output = Join-Path $root 'dist\store'
New-Item -ItemType Directory -Force $output | Out-Null
$file = "$output\Spyglass-Capture-$package.msix"
$said = & "$tools\makeappx.exe" pack /d $folder /p $file /o
if ($LASTEXITCODE) { $said; throw 'makeappx failed' }
"$(Get-Content "$folder\store.txt") $package"
Get-Item $file | Select-Object FullName, @{ n = 'MB'; e = { [math]::Round($_.Length / 1MB, 2) } }
