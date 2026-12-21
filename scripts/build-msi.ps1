# 构建 OpenStark MSI 安装包（WiX 6 通过 .config/dotnet-tools.json 固定，首次运行先 dotnet tool restore）
# 用法：powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build-msi.ps1 [-Configuration release]
param(
    [string]$Configuration = "release"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    if ($Configuration -eq "release") {
        cargo build --release -p openstark-app
    } else {
        cargo build -p openstark-app
    }
    if ($LASTEXITCODE -ne 0) { throw "cargo build 失败" }

    $profile = "target\$Configuration"
    $binary = Join-Path $profile "OpenStark.exe"
    $agent = Join-Path $profile "openstark-agent"
    if (-not (Test-Path $binary)) { throw "缺少 $binary，请先构建 openstark-app" }
    if (-not (Test-Path $agent)) {
        # 阶段 0 骨架：openstark-agent 为 Linux 目标，在阶段 2 才纳入构建，先用占位文件打包
        New-Item -ItemType File -Path $agent -Force | Out-Null
        Write-Host "警告：未找到 openstark-agent，先用占位文件打包（阶段 2 构建 Linux 目标）"
    }

    $version = "0.1.0"
    $dist = Join-Path $root "dist"
    New-Item -ItemType Directory -Path $dist -Force | Out-Null
    $msi = Join-Path $dist "OpenStark-$version-x64.msi"

    dotnet tool run wix extension add WixToolset.UI.wixext/6.0.2 | Out-Null
    dotnet tool run wix build installer\OpenStark.wxs `
        -arch x64 `
        -ext WixToolset.UI.wixext `
        -d BinaryDir=$profile `
        -d AgentDir=$profile `
        -out $msi
    if ($LASTEXITCODE -ne 0) { throw "wix build 失败" }
    Write-Host "已生成 $msi"
}
finally {
    Pop-Location
}
