# scripts/build-portable.ps1
# Compila VideoCutter en release (sin instalador) y empaqueta un .zip portable
# listo para ejecutar en cualquier Windows 10/11 (x64) sin instalar nada.
#
# Uso:
#   powershell -ExecutionPolicy Bypass -File scripts/build-portable.ps1

$ErrorActionPreference = 'Stop'

$root      = Split-Path -Parent $PSScriptRoot
$resSrc    = Join-Path $root 'src-tauri\resources'
$ffmpeg    = Join-Path $resSrc 'ffmpeg.exe'
$ffprobe   = Join-Path $resSrc 'ffprobe.exe'
$outRoot   = Join-Path $root 'dist-portable'
$stageDir  = Join-Path $outRoot 'VideoCutter'
$stageRes  = Join-Path $stageDir 'resources'
$zipPath   = Join-Path $outRoot 'VideoCutter-portable-win-x64.zip'

if (-not (Test-Path $ffmpeg) -or -not (Test-Path $ffprobe)) {
    throw "Faltan ffmpeg.exe o ffprobe.exe en src-tauri\resources\. Ejecuta primero scripts\fetch-binaries.ps1"
}

Push-Location $root
try {
    Write-Host "Compilando VideoCutter (release, sin instalador)..." -ForegroundColor Cyan
    npm run tauri build -- --no-bundle
    if ($LASTEXITCODE -ne 0) {
        throw "Falló la compilación de Tauri (código $LASTEXITCODE)."
    }

    $exeSrc = Join-Path $root 'src-tauri\target\release\videocutter.exe'
    if (-not (Test-Path $exeSrc)) {
        throw "No se encontró el binario compilado en: $exeSrc"
    }

    Write-Host "Preparando carpeta portable..." -ForegroundColor Cyan
    if (Test-Path $stageDir) { Remove-Item $stageDir -Recurse -Force }
    if (Test-Path $zipPath)  { Remove-Item $zipPath -Force }
    New-Item -ItemType Directory -Force -Path $stageRes | Out-Null

    Copy-Item $exeSrc  (Join-Path $stageDir 'VideoCutter.exe') -Force
    Copy-Item $ffmpeg  (Join-Path $stageRes 'ffmpeg.exe')      -Force
    Copy-Item $ffprobe (Join-Path $stageRes 'ffprobe.exe')     -Force

    Write-Host "Comprimiendo ZIP portable..." -ForegroundColor Cyan
    Compress-Archive -Path $stageDir -DestinationPath $zipPath -CompressionLevel Optimal

    $sizeMb = [Math]::Round((Get-Item $zipPath).Length / 1MB, 1)
    Write-Host "`nListo: $zipPath ($sizeMb MB)" -ForegroundColor Green
    Write-Host "Puedes descomprimirlo donde quieras y arrastrar videos sobre VideoCutter.exe." -ForegroundColor DarkGray
} finally {
    Pop-Location
}
