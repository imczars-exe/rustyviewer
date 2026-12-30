# Builds the rustyfiles add-on for local testing: a ZIP with the viewer and a local list.
# Usage: .\empaquetar.ps1 -Exe <built rustyviewer.exe>
param([string]$Exe = "$PSScriptRoot\target\release\rustyviewer.exe", [string]$Salida = "$PSScriptRoot\paquete")
$ErrorActionPreference = 'Stop'
$version = '0.2.3'
New-Item -ItemType Directory -Path $Salida -Force | Out-Null
$zip = Join-Path $Salida "rustyviewer-$version-x64.zip"
# rustyfiles requires rustyviewer.exe at the root of the ZIP.
Compress-Archive -LiteralPath $Exe, "$PSScriptRoot\LICENSE", "$PSScriptRoot\LICENCIAS-RUST.txt" -DestinationPath $zip -Force
$lista = @{ addons = @(@{
    id = 'rustyviewer'; name = 'rustyviewer'; version = $version; license = 'MIT'; source = ''
    by = 'community'; author = 'rustyviewer'; experimental = $true
    files = @{ x64 = @{ url = $zip; sha256 = (Get-FileHash -LiteralPath $zip).Hash.ToLowerInvariant(); size = (Get-Item -LiteralPath $zip).Length } }
    summary = 'Photo and video viewer.'
    description = 'Opens photos and videos and browses their folder. No network use. Uses the Windows codecs.'
}) }
$json = Join-Path $Salida 'addons-local.json'
[IO.File]::WriteAllText($json, ($lista | ConvertTo-Json -Depth 6), [Text.UTF8Encoding]::new($false))
"Local list: $json"
