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

    # 构建 Linux musl 静态链接的远端 agent（Windows 无 cc，使用 rust-lld 链接）
    $prevRustFlags = $env:RUSTFLAGS
    $env:RUSTFLAGS = "-C linker=rust-lld"
    try {
        cargo build -p openstark-agent --target x86_64-unknown-linux-musl --release
        if ($LASTEXITCODE -ne 0) { throw "cargo build (openstark-agent musl) 失败" }
    } finally {
        $env:RUSTFLAGS = $prevRustFlags
    }

    $profile = "target\$Configuration"
    $binary = Join-Path $profile "OpenStark.exe"
    $agent = Join-Path $profile "openstark-agent"
    if (-not (Test-Path $binary)) { throw "缺少 $binary，请先构建 openstark-app" }
    $agentSource = Join-Path $root (Join-Path "target\x86_64-unknown-linux-musl\release" "openstark-agent")
    if (-not (Test-Path $agentSource)) { throw "缺少 $agentSource，请先构建 openstark-agent" }
    Copy-Item -Path $agentSource -Destination $agent -Force

    $version = "0.0.10"
    $dist = Join-Path $root "dist"
    New-Item -ItemType Directory -Path $dist -Force | Out-Null
    $msi = Join-Path $dist "OpenStark-$version-x64.msi"

    dotnet tool run wix extension add WixToolset.UI.wixext/6.0.2 | Out-Null
    dotnet tool run wix build installer\OpenStark.wxs `
        -arch x64 `
        -ext WixToolset.UI.wixext `
        -culture zh-CN `
        -d BinaryDir=$profile `
        -d AgentDir=$profile `
        -d IconFile=$root\assets\icons\app.ico `
        -d ScriptDir=$root\installer `
        -d WixUIBannerBmp=$root\installer\banner.bmp `
        -d WixUIDialogBmp=$root\installer\dialog.bmp `
        -out $msi
    if ($LASTEXITCODE -ne 0) { throw "wix build 失败" }
    Write-Host "已生成 $msi"
}
finally {
    Pop-Location
}
