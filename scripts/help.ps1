# Makes the one-page manual with a search from docs\user-guide.md, so there is one text to keep right.
param([Parameter(Mandatory)][string]$Output)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$body = (ConvertFrom-Markdown -Path (Join-Path $root 'docs\user-guide.md')).Html
# Other documents are not beside the page, so their links lead to the project.
$docs = 'https://github.com/Nautic-Administration-Tools/spyglass-capture/blob/main/docs/'
$body = [regex]::Replace($body, 'href="(?![a-z]+:|#)([^"]+)"', "href=`"$docs`$1`"")
# The pictures go into the page itself, so that it stays one file.
$body = [regex]::Replace($body, 'src="\.\./([^"]+\.png)"', {
        param($found)
        $bytes = [IO.File]::ReadAllBytes((Join-Path $root $found.Groups[1].Value))
        'src="data:image/png;base64,' + [Convert]::ToBase64String($bytes) + '"'
    })
$page = Get-Content (Join-Path $PSScriptRoot 'help.html') -Raw
# "0.6.0-beta" is shown as "Beta 0.6.0", as in the program.
$number, $stage = [regex]::Match((Get-Content (Join-Path $root 'Cargo.toml') -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value -split '-'
$label = if ($stage) { "$($stage.Substring(0, 1).ToUpper() + $stage.Substring(1)) $number" } else { $number }
[IO.File]::WriteAllText($Output, $page.Replace('<!--VERSION-->', $label).Replace('<!--GUIDE-->', $body))
