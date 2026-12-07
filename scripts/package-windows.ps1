param(
    [switch]$SelfContained
)

$ErrorActionPreference = "Stop"

$RootDir = Split-Path -Parent $PSScriptRoot
$OutDir = Join-Path $RootDir "dist\windows"

Write-Host "==> Building Rust core helper (gcloud-auth-watch.exe)..."
Push-Location $RootDir
try {
    cargo build --release -p gcloud-auth-watch
} finally {
    Pop-Location
}

if (Test-Path $OutDir) {
    Remove-Item -Recurse -Force $OutDir
}
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

$Csproj = Join-Path $RootDir "apps\windows\GCloudAuthWatch.Tray\GCloudAuthWatch.Tray.csproj"

if ($SelfContained) {
    Write-Host "==> Publishing self-contained single-file C# (.NET 8) Windows Tray app..."
    dotnet publish $Csproj -c Release -r win-x64 --self-contained true `
        -p:PublishSingleFile=true `
        -p:IncludeNativeLibrariesForSelfExtract=true `
        -p:DebugType=None `
        -p:DebugSymbols=false `
        -o $OutDir --nologo
} else {
    Write-Host "==> Publishing framework-dependent C# (.NET 8) Windows Tray app..."
    dotnet publish $Csproj -c Release -p:DebugType=None -p:DebugSymbols=false -o $OutDir --nologo
}

Copy-Item (Join-Path $RootDir "target\release\gcloud-auth-watch.exe") (Join-Path $OutDir "gcloud-auth-watch.exe") -Force
Copy-Item (Join-Path $RootDir "LICENSE") (Join-Path $OutDir "LICENSE") -Force
Copy-Item (Join-Path $RootDir "README.md") (Join-Path $OutDir "README.md") -Force

Write-Host "==> Done! Windows tray package created at: $OutDir"
