# Makes the one-page manual with a search from docs\user-guide.md, so there is one text to keep right.
param([Parameter(Mandatory)][string]$Output)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$body = (ConvertFrom-Markdown -Path (Join-Path $root 'docs\user-guide.md')).Html
# Other documents are not beside the page, so their links lead to the project.
$docs = 'https://github.com/Nautic-Administration-Tools/spyglass-capture/blob/main/docs/'
$body = [regex]::Replace($body, 'href="(?![a-z]+:|#)([^"]+)"', "href=`"$docs`$1`"")
$page = Get-Content (Join-Path $PSScriptRoot 'help.html') -Raw
[IO.File]::WriteAllText($Output, $page.Replace('<!--GUIDE-->', $body))
