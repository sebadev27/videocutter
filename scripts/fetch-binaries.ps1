# scripts/fetch-binaries.ps1
# Descarga ffmpeg.exe + ffprobe.exe (build GPL de gyan.dev) y, opcionalmente,
# mpv-2.dll (build de zhongfly) dentro de src-tauri/resources/.
#
# Uso:
#   pwsh -File scripts/fetch-binaries.ps1            # solo ffmpeg/ffprobe
#   pwsh -File scripts/fetch-binaries.ps1 -IncludeMpv  # incluye mpv-2.dll (fase 6)

param(
    [switch]$IncludeMpv
)

$ErrorActionPreference = 'Stop'
$ProgressPreference    = 'SilentlyContinue'

# Resuelve la carpeta resources/ relativa a este script.
$root   = Split-Path -Parent $PSScriptRoot      # = carpeta del proyecto
$resDir = Join-Path $root 'src-tauri\resources'
New-Item -ItemType Directory -Force -Path $resDir | Out-Null

function Invoke-Download($url, $outFile, $label) {
    if (Test-Path $outFile) {
        Write-Host "  $label ya existe, se omite." -ForegroundColor DarkGray
        return
    }
    Write-Host "  Descargando $label..." -ForegroundColor Cyan
    Invoke-WebRequest -Uri $url -OutFile $outFile -UseBasicParsing
}

# --- ffmpeg + ffprobe (gyan.dev, essentials GPL) ---
$ffZip = Join-Path $resDir 'ff.zip'
$tmp   = Join-Path $resDir 'ex'
Invoke-Download 'https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip' $ffZip 'ffmpeg zip'

Write-Host "  Extrayendo ffmpeg.exe + ffprobe.exe..." -ForegroundColor Cyan
Expand-Archive -Path $ffZip -DestinationPath $tmp -Force
$ff = Get-ChildItem -Path $tmp -Recurse -Filter ffmpeg.exe  | Select-Object -First 1
$fp = Get-ChildItem -Path $tmp -Recurse -Filter ffprobe.exe | Select-Object -First 1
Copy-Item $ff.FullName (Join-Path $resDir 'ffmpeg.exe')  -Force
Copy-Item $fp.FullName (Join-Path $resDir 'ffprobe.exe') -Force
Remove-Item $ffZip -Force
Remove-Item $tmp -Recurse -Force
Write-Host "  ffmpeg + ffprobe listos." -ForegroundColor Green

# --- mpv-2.dll (zhongfly) — solo cuando se pide (fase 6) ---
if ($IncludeMpv) {
    Write-Host "Buscando último release de mpv-dev (zhongfly)..." -ForegroundColor Cyan
    $api     = 'https://api.github.com/repos/zhongfly/mpv-windows/releases/latest'
    $release = Invoke-RestMethod -Uri $api -UseBasicParsing
    $asset   = $release.assets | Where-Object { $_.name -match 'mpv-dev-x86_64.*\.7z' } | Select-Object -First 1
    if (-not $asset) { throw "No se encontró el asset mpv-dev-x86_64*.7z en el release." }

    $dl  = Join-Path $resDir 'mpv-dev.7z'
    Invoke-Download $asset.browser_download_url $dl 'mpv-dev.7z'
    Write-Host "  Extrae manualmente mpv-2.dll con 7-Zip desde: $dl" -ForegroundColor Yellow
    Write-Host "  (Se automatizara cuando se instale 7-Zip en la fase 6.)" -ForegroundColor DarkGray
}

Write-Host "`nDONE." -ForegroundColor Green
Get-ChildItem $resDir | Format-Table Name, Length
