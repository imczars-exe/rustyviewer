# Registers the viewer for the current user (no administrator). -Remove undoes it.
# Windows does not let a script pick the default app: confirm it in Settings.
# Usage: .\registrar.ps1 [-Exe <path to rustyviewer.exe>] [-Remove]
param([string]$Exe = "$PSScriptRoot\target\release\rustyviewer.exe", [switch]$Remove)
$ErrorActionPreference = 'Stop'
$id = 'rustyviewer.media'
$extensiones = '.jpg', '.jpeg', '.png', '.gif', '.webp', '.avif', '.bmp', '.heic', '.heif', '.tif', '.tiff', '.ico', '.mp4', '.mkv', '.mov', '.avi', '.webm', '.mp3', '.wav', '.flac', '.m4a', '.aac', '.ogg', '.opus', '.wma'
$clases = 'HKCU:\Software\Classes'

function Set-Valor($clave, $nombre, $valor) {
    if (-not (Test-Path $clave)) { New-Item -Path $clave -Force | Out-Null }
    New-ItemProperty -Path $clave -Name $nombre -Value $valor -PropertyType String -Force | Out-Null
}

if ($Remove) {
    foreach ($e in $extensiones) {
        Remove-ItemProperty -Path "$clases\$e\OpenWithProgids" -Name $id -ErrorAction SilentlyContinue
    }
    Remove-ItemProperty -Path 'HKCU:\Software\RegisteredApplications' -Name 'rustyviewer' -ErrorAction SilentlyContinue
    foreach ($k in "$clases\$id", "$clases\Applications\rustyviewer.exe", 'HKCU:\Software\rustyviewer') {
        if (Test-Path $k) { Remove-Item -Path $k -Recurse -Force }
    }
} else {
    if (-not (Test-Path $Exe)) { throw "Not found: $Exe" }
    $Exe = (Resolve-Path $Exe).Path
    $orden = "`"$Exe`" `"%1`""
    Set-Valor "$clases\$id" '(default)' 'Photo or video (rustyviewer)'
    Set-Valor "$clases\$id\shell\open\command" '(default)' $orden
    Set-Valor "$clases\Applications\rustyviewer.exe" 'FriendlyAppName' 'rustyviewer'
    Set-Valor "$clases\Applications\rustyviewer.exe\shell\open\command" '(default)' $orden
    Set-Valor 'HKCU:\Software\rustyviewer\Capabilities' 'ApplicationName' 'rustyviewer'
    Set-Valor 'HKCU:\Software\rustyviewer\Capabilities' 'ApplicationDescription' 'Photo and video viewer'
    foreach ($e in $extensiones) {
        Set-Valor "$clases\$e\OpenWithProgids" $id ''
        Set-Valor "$clases\Applications\rustyviewer.exe\SupportedTypes" $e ''
        Set-Valor 'HKCU:\Software\rustyviewer\Capabilities\FileAssociations' $e $id
    }
    Set-Valor 'HKCU:\Software\RegisteredApplications' 'rustyviewer' 'Software\rustyviewer\Capabilities'
}

# Tell Explorer the associations changed.
Add-Type -Namespace Win -Name Shell -MemberDefinition '[System.Runtime.InteropServices.DllImport("shell32.dll")] public static extern void SHChangeNotify(int e, int f, System.IntPtr a, System.IntPtr b);'
[Win.Shell]::SHChangeNotify(0x08000000, 0, [IntPtr]::Zero, [IntPtr]::Zero)
"Done."
