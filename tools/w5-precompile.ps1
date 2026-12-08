# W5 cache-only launcher. Lives in the installation's bin folder.
# Default is Series S; -SeriesX uses the same profile as series-x.cmd.
param([switch]$SeriesX)
$ErrorActionPreference = 'Stop'
$bin = $PSScriptRoot
$here = Split-Path -Parent $bin
$source = Join-Path $bin 'launch.ps1'
if (Get-Process -Name larp -ErrorAction SilentlyContinue) {
    throw 'Close the running LARP instance before precompiling.'
}
if (-not (Test-Path -LiteralPath $source -PathType Leaf)) { throw 'Missing bin\launch.ps1' }
if (-not (Test-Path -LiteralPath (Join-Path $bin 'larp.exe') -PathType Leaf)) { throw 'Missing bin\larp.exe' }

# Work from the actual installed launcher, not a replacement options file.
# Inject after its environment cleanup and all normal graphics settings.
$code = [IO.File]::ReadAllText($source)
$cleanup = 'Get-ChildItem env:LARP_* | ForEach-Object { Remove-Item "env:$($_.Name)" }'
$anchor = '$logs = Join-Path $here ''logs'''
$logAnchor = '$log = Join-Path $logs ''play.log'''
foreach ($needle in @($cleanup, $anchor, $logAnchor)) {
    if ([regex]::Matches($code, [regex]::Escape($needle)).Count -ne 1) {
        throw 'Installed launcher differs from the verified layout. No files were modified.'
    }
}
if ($code.IndexOf($cleanup) -ge $code.IndexOf($anchor) -or
    $code.IndexOf($anchor) -ge $code.IndexOf($logAnchor)) {
    throw 'Unexpected launcher order. No files were modified.'
}
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$name = "precompile-$stamp-$PID.log"
$logPath = Join-Path (Join-Path $here 'logs') $name
$injection = @'
$env:LARP_PRELOAD = '1'
$env:LARP_PRELOAD_THREADS = '4'
$env:LARP_PRELOAD_FLUSH_S = '180'
$env:LARP_KEEP_GRAPHICS_PIPELINES = '0'
$env:LARP_CARD_TIMES = '0'
'@
$code = $code.Replace($anchor, ($injection + [Environment]::NewLine + $anchor))
$code = $code.Replace($logAnchor, ('$log = Join-Path $logs ''' + $name + ''''))
$temp = Join-Path $bin "launch-precompile-$PID.ps1"
if (Test-Path -LiteralPath $temp) { throw "Temporary launcher already exists: $temp" }
$exitCode = 1
try {
    [IO.File]::WriteAllText($temp, $code, [Text.UTF8Encoding]::new($true))
    Write-Host 'Preparing known pipeline blobs using the installed runtime and settings.'
    Write-Host 'The runtime may open its normal window; it should exit before gameplay.'
    Write-Host "Dedicated log: $logPath"
    $launchArgs = @('-NoProfile','-ExecutionPolicy','Bypass','-File',$temp)
    if (-not $SeriesX) { $launchArgs += '-SeriesS' }
    & powershell.exe @launchArgs
    $exitCode = $LASTEXITCODE
    if ($exitCode -ne 0) { throw "Preload exited with code $exitCode. See $logPath" }
    if (-not (Test-Path -LiteralPath $logPath)) { throw 'Preload log missing.' }
    $log = [IO.File]::ReadAllText($logPath) -replace '\x1B\[[0-?]*[ -/]*[@-~]', ''
    if ($log -notmatch 'pipelines: preload done, leaving[^\r\n]*blobs_not_written=0(?:\s|$)') {
        throw 'The expected preload completion marker was not found. Cache completion is unverified.'
    }
    Write-Host 'Preload finished and reported no queued blob writes remaining.'
    Write-Host 'This does not guarantee every future pipeline exists or is live in memory.'
    $exitCode = 0
} catch {
    $exitCode = 1
    Write-Warning $_.Exception.Message
} finally {
    Remove-Item -LiteralPath $temp -ErrorAction SilentlyContinue
}
exit $exitCode
