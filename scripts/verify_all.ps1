$ErrorActionPreference = 'Continue'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    $defaultCargoBin = if ($env:CARGO_HOME) {
        Join-Path $env:CARGO_HOME "bin"
    } else {
        Join-Path $HOME ".cargo\bin"
    }
    if (Test-Path $defaultCargoBin) {
        $env:PATH = "$defaultCargoBin;$env:PATH"
    }
}

$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo

Write-Output "=== 1. CARGO RELEASE TEST SUITE ==="
cmd /c "cargo test --release --workspace -- --nocapture 2>&1"
$testCode = $LASTEXITCODE
Write-Output "CARGO_TEST_EXIT=$testCode"
if ($testCode -ne 0) { exit $testCode }

Write-Output "=== 2. GPU 1:1 BIT-EXACT + 2048x20000 GIANT TILE SELF-TEST ==="
$pGpu = Start-Process -FilePath "$repo\dist\Zero.exe" -ArgumentList "--self-test-gpu" -Wait -PassThru -NoNewWindow
Write-Output "GPU_SELF_TEST_EXIT=$($pGpu.ExitCode)"
if ($pGpu.ExitCode -ne 0) { exit $pGpu.ExitCode }

Write-Output "=== 3. SESSION 1 LIVE BORDERLESS SHADOWLESS + ZERO FILE-LOCK + F5 PREFS TEST ==="
$lockDir = Join-Path $env:TEMP "ZeroLiveLockTest"
if (Test-Path $lockDir) { Remove-Item -Recurse -Force $lockDir }
New-Item -ItemType Directory -Force -Path $lockDir | Out-Null
$sampleImg = Join-Path $lockDir "live_lock_sample.png"

Add-Type -AssemblyName System.Drawing
$bmp = New-Object System.Drawing.Bitmap(320, 240)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.Clear([System.Drawing.Color]::FromArgb(255, 40, 120, 220))
$g.Dispose()
$bmp.Save($sampleImg, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()

$taskName = "ZeroInteractiveVerifyTmp"
$stillAlive = $false
$fileDeleted = $false
$dirDeleted = $false
$prefsOk = $false
$sw = [System.Diagnostics.Stopwatch]::StartNew()
try {
    Unregister-ScheduledTask -TaskName $taskName -Confirm:$false -ErrorAction SilentlyContinue
    $action = New-ScheduledTaskAction -Execute "$repo\dist\Zero.exe" -Argument "--no-activate `"$sampleImg`"" -WorkingDirectory $lockDir
    $principal = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive -RunLevel Limited
    Register-ScheduledTask -TaskName $taskName -Action $action -Principal $principal -Force | Out-Null
    Start-ScheduledTask -TaskName $taskName
    Start-Sleep -Milliseconds 1200

    $proc = Get-Process -Name "Zero" -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($null -ne $proc) {
        $stillAlive = (-not $proc.HasExited) -and ($proc.SessionId -eq 1)
        Write-Output "ZERO_ALIVE_WHILE_TESTING=$stillAlive (PID=$($proc.Id) SessionId=$($proc.SessionId) WorkingSetMB=$([math]::Round($proc.WorkingSet64/1MB,1)))"
    } else {
        Write-Output "ZERO_ALIVE_WHILE_TESTING=False (NOT_RUNNING)"
    }

    try {
        Remove-Item -Force $sampleImg -ErrorAction Stop
        $fileDeleted = -not (Test-Path $sampleImg)
        Remove-Item -Force $lockDir -ErrorAction Stop
        $dirDeleted = -not (Test-Path $lockDir)
    } catch {
        Write-Output "LOCK_DELETE_ERR=$($_.Exception.Message)"
    }
    Write-Output "LIVE_FILE_DELETED=$fileDeleted"
    Write-Output "LIVE_DIR_DELETED=$dirDeleted"

    $sw.Restart()
    if ($null -ne $proc -and -not $proc.HasExited) {
        Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
        $proc.WaitForExit(1000) | Out-Null
    }
    $sw.Stop()

    # Also test F5 Preferences panel renders cleanly in Session 1 (auto-closes after 350ms)
    $actionPrefs = New-ScheduledTaskAction -Execute "$repo\dist\Zero.exe" -Argument "--self-test-prefs"
    Register-ScheduledTask -TaskName $taskName -Action $actionPrefs -Principal $principal -Force | Out-Null
    Start-ScheduledTask -TaskName $taskName
    Start-Sleep -Milliseconds 1200
    $info = Get-ScheduledTaskInfo -TaskName $taskName
    $prefsOk = ($info.LastTaskResult -eq 0)
    Write-Output "F5_PREFS_SESSION1_RESULT=$($info.LastTaskResult) OK=$prefsOk"
} finally {
    Unregister-ScheduledTask -TaskName $taskName -Confirm:$false -ErrorAction SilentlyContinue
}
$rem = @(Get-Process -Name "Zero" -ErrorAction SilentlyContinue).Count
Write-Output "EXIT_MS=$($sw.ElapsedMilliseconds) REMAINING_ZERO_PROCS=$rem"

Write-Output "=== 4. HKCU CONTEXT MENU TOGGLE ZERO-RESIDUE TEST ==="
$p1 = Start-Process -FilePath "$repo\dist\Zero.exe" -ArgumentList "--enable-context-menu" -Wait -PassThru -NoNewWindow
$ctxOn = Test-Path "HKCU:\Software\Classes\SystemFileAssociations\image\shell\ZeroViewer"
$capOn = Test-Path "HKCU:\Software\Zero\Capabilities"
$p2 = Start-Process -FilePath "$repo\dist\Zero.exe" -ArgumentList "--disable-context-menu" -Wait -PassThru -NoNewWindow
$ctxOff = -not (Test-Path "HKCU:\Software\Classes\SystemFileAssociations\image\shell\ZeroViewer")
$capOff = -not (Test-Path "HKCU:\Software\Zero")

$noStrayDll = @(Get-ChildItem -LiteralPath (Join-Path $repo "dist") -Filter "*.dll" -ErrorAction SilentlyContinue).Count -eq 0
Write-Output "CTX_MENU: enable=$($p1.ExitCode)/$ctxOn/$capOn disable=$($p2.ExitCode)/$ctxOff/$capOff"
Write-Output "NO_STRAY_DLL=$noStrayDll"

if (-not ($stillAlive -and $fileDeleted -and $dirDeleted -and $prefsOk -and $ctxOn -and $capOn -and $ctxOff -and $capOff -and $noStrayDll -and $rem -eq 0)) {
    Write-Output "VERIFY_FAILED"
    exit 2
}
Write-Output "=== ALL_VERIFICATIONS_PASSED ==="
