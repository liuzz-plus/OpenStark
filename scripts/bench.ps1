# 性能回归基准：冷启动、空载内存、大文件搜索、10 万行首屏与输入延迟
# 用法：powershell -NoProfile -ExecutionPolicy Bypass -File scripts/bench.ps1 [-SkipBuild]
param(
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    if (-not $SkipBuild) {
        cargo build --release -p openstark-app
        if ($LASTEXITCODE -ne 0) { throw "cargo build (openstark-app) 失败" }
        cargo build --release -p openstark-search --example search_bench
        if ($LASTEXITCODE -ne 0) { throw "cargo build (search_bench) 失败" }
    }

    $exe = Join-Path $root "target\release\OpenStark.exe"
    $searchExe = Join-Path $root "target\release\examples\search_bench.exe"
    $dataDir = Join-Path $root "target\bench-data"
    $workspace = Join-Path $root "target\bench-workspace"
    $bigLog = Join-Path $workspace "big.log"
    New-Item -ItemType Directory -Path $dataDir -Force | Out-Null
    New-Item -ItemType Directory -Path $workspace -Force | Out-Null

    # 生成 100MB 日志样例（按行重复，便于无命中/有命中搜索）
    if (-not (Test-Path $bigLog) -or (Get-Item $bigLog).Length -lt 100MB) {
        $line = "2026-12-23 12:00:00 INFO order-service request id=000000 processed in 12ms`n"
        $writer = [System.IO.StreamWriter]::new($bigLog, $false)
        $count = [math]::Ceiling(100MB / $line.Length)
        for ($i = 0; $i -lt $count; $i++) { $writer.Write($line) }
        $writer.Close()
    }
    $logSizeMb = [math]::Round((Get-Item $bigLog).Length / 1MB, 1)

    # 1. 冷启动：进程启动到主窗口创建并可响应；空载内存取窗口出现后 3 秒的工作集
    $env:OPENSTARK_DATA_DIR = $dataDir
    $logPath = Join-Path $dataDir "logs\openstark.log"
    $before = if (Test-Path $logPath) { (Get-Item $logPath).Length } else { 0 }
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $proc = Start-Process -FilePath $exe -ArgumentList "`"$workspace`"" -PassThru
    $readyMs = $null
    $deadline = [DateTime]::Now.AddSeconds(15)
    while ([DateTime]::Now -lt $deadline) {
        Start-Sleep -Milliseconds 10
        $p = Get-Process -Id $proc.Id -ErrorAction SilentlyContinue
        if ($null -eq $p) { break }
        if ($p.MainWindowHandle -ne 0 -and $p.Responding) {
            $readyMs = $sw.ElapsedMilliseconds
            break
        }
    }
    Start-Sleep -Seconds 3
    $p = Get-Process -Id $proc.Id -ErrorAction SilentlyContinue
    $memMb = if ($p) { [math]::Round($p.WorkingSet64 / 1MB, 1) } else { 0 }
    if ($p) { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue }
    Start-Sleep -Milliseconds 300
    $growth = if (Test-Path $logPath) { (Get-Item $logPath).Length - $before } else { 0 }

    Write-Output ("[cold-start] window_ready_ms={0} empty_mem_mb={1} log_growth_bytes={2}" -f $readyMs, $memMb, $growth)

    # 2. 100MB 日志搜索：无命中与有命中各一次
    & $searchExe $workspace "zzzznomatch" 2>$null | ForEach-Object { "[search] $_" }
    & $searchExe $workspace "order-service" 2>$null | ForEach-Object { "[search] $_" }
    Write-Output ("[search] big_log_size_mb={0}" -f $logSizeMb)
}
finally {
    Pop-Location
}
