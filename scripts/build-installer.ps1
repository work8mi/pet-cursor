$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$toolchain = Join-Path $root '.toolchain'
$env:RUSTUP_HOME = Join-Path $toolchain 'rustup'
$env:CARGO_HOME = Join-Path $toolchain 'cargo'
$env:PATH = "$(Join-Path $toolchain 'cargo\bin');$env:PATH"

Push-Location $root
try {
    Write-Host "=== 1/5 Running unit tests ===" -ForegroundColor Cyan
    cargo test
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    Write-Host "=== 2/5 Building release binary ===" -ForegroundColor Cyan
    cargo build --release
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $exe = Join-Path $root 'target\release\pet-cursor.exe'
    $distDir = Join-Path $root 'dist'
    $assetsDir = Join-Path $root 'assets'
    New-Item -ItemType Directory -Force -Path $distDir, $assetsDir | Out-Null

    Write-Host "=== 3/5 Running smoke test, exporting icon & demo GIF ===" -ForegroundColor Cyan
    $p1 = Start-Process -FilePath $exe -ArgumentList '--smoke-test' -Wait -PassThru -NoNewWindow
    if ($p1.ExitCode -ne 0) { throw "smoke-test failed with code $($p1.ExitCode)" }

    $icoPath = Join-Path $assetsDir 'pet-cursor.ico'
    $p2 = Start-Process -FilePath $exe -ArgumentList '--export-ico', $icoPath -Wait -PassThru -NoNewWindow
    if ($p2.ExitCode -ne 0) { throw "export-ico failed with code $($p2.ExitCode)" }

    $gifPath = Join-Path $distDir 'pet-cursor-demo.gif'
    $p3 = Start-Process -FilePath $exe -ArgumentList '--render-demo-gif', $gifPath -Wait -PassThru -NoNewWindow
    if ($p3.ExitCode -ne 0) { throw "render-demo-gif failed with code $($p3.ExitCode)" }

    # Gracefully stop running dist\pet-cursor.exe if locked before updating
    $running = Get-Process -Name 'pet-cursor' -ErrorAction SilentlyContinue
    if ($running) {
        $running | ForEach-Object { $_.CloseMainWindow() | Out-Null }
        Start-Sleep -Milliseconds 500
    }
    Copy-Item $exe (Join-Path $distDir 'pet-cursor.exe') -Force

    Write-Host "=== 4/5 Compiling Windows Installer (Inno Setup 6) ===" -ForegroundColor Cyan
    $iscc = Join-Path $toolchain 'inno\ISCC.exe'
    if (-not (Test-Path $iscc)) {
        throw "Inno Setup compiler not found at $iscc"
    }
    $iss = Join-Path $root 'installer\pet-cursor.iss'
    & $iscc $iss
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    Write-Host "=== 5/5 Artifacts ready ===" -ForegroundColor Green
    Get-ChildItem $distDir | Select-Object Name, @{N='SizeKB';E={[math]::Round($_.Length/1KB,1)}}
} finally {
    Pop-Location
}
