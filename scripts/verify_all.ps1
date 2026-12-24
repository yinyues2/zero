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

Write-Output "=== 4. HKCU CONTEXT MENU & THUMBNAIL PROVIDER ZERO-RESIDUE TEST ==="
$thumbClsid = "{8F4E29C1-5B73-4D6A-9E18-3A2C7B0F5D41}"
$p1 = Start-Process -FilePath "$repo\dist\Zero.exe" -ArgumentList "--enable-context-menu" -Wait -PassThru -NoNewWindow
$ctxOn = Test-Path "HKCU:\Software\Classes\SystemFileAssociations\image\shell\ZeroViewer"
$capOn = Test-Path "HKCU:\Software\Zero\Capabilities"
$thOn = Test-Path "HKCU:\Software\Classes\CLSID\$thumbClsid\InProcServer32"

# Verify real Windows Shell IShellItemImageFactory thumbnail generation + zero file lock in Session 1 (same context as File Explorer)
$thHelperPs1 = Join-Path $env:TEMP "zero_verify_shell_thumb.ps1"
$thResultTxt = Join-Path $env:TEMP "zero_verify_shell_thumb.txt"
if (Test-Path $thResultTxt) { Remove-Item -Force $thResultTxt -ErrorAction SilentlyContinue }
@'
$ErrorActionPreference = 'Continue'
$resPath = Join-Path $env:TEMP "zero_verify_shell_thumb.txt"
Add-Type @"
using System;
using System.Runtime.InteropServices;

public static class VerifyShellThumb {
    [StructLayout(LayoutKind.Sequential)]
    public struct SIZE { public int cx; public int cy; }

    [ComImport]
    [Guid("bcc18b79-ba16-442f-80c4-8a59c30c463b")]
    [InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IShellItemImageFactory {
        [PreserveSig]
        int GetImage(SIZE size, int flags, out IntPtr phbm);
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    static extern int SHCreateItemFromParsingName(string pszPath, IntPtr pbc, [In] ref Guid riid, out IShellItemImageFactory ppv);

    [DllImport("gdi32.dll")]
    static extern bool DeleteObject(IntPtr hObject);

    public static bool TryThumb(string path) {
        Guid iid = new Guid("bcc18b79-ba16-442f-80c4-8a59c30c463b");
        IShellItemImageFactory fac;
        if (SHCreateItemFromParsingName(path, IntPtr.Zero, ref iid, out fac) != 0 || fac == null) return false;
        IntPtr hbm = IntPtr.Zero;
        int hr = fac.GetImage(new SIZE { cx = 256, cy = 256 }, 0x08, out hbm);
        if (hbm != IntPtr.Zero) DeleteObject(hbm);
        Marshal.ReleaseComObject(fac);
        return hr == 0;
    }
}
"@

$thDir = Join-Path $env:TEMP "ZeroShellThumbVerifyTmp"
if (Test-Path $thDir) { Remove-Item -Recurse -Force $thDir }
New-Item -ItemType Directory -Force -Path $thDir | Out-Null
$svgPath = Join-Path $thDir "sample_verify.svg"
$ppmPath = Join-Path $thDir "sample_verify.ppm"
$tgaPath = Join-Path $thDir "sample_verify.tga"

[System.IO.File]::WriteAllText($svgPath, '<svg xmlns="http://www.w3.org/2000/svg" width="120" height="80"><rect width="120" height="80" fill="#22aa66"/></svg>')
$ppmBytes = [System.Text.Encoding]::ASCII.GetBytes("P6`n8 8`n255`n") + (New-Object byte[] (8*8*3))
[System.IO.File]::WriteAllBytes($ppmPath, $ppmBytes)
$tgaBytes = New-Object byte[] (18 + 8*8*4)
$tgaBytes[2] = 2; $tgaBytes[12] = 8; $tgaBytes[14] = 8; $tgaBytes[16] = 32; $tgaBytes[17] = 0x28
[System.IO.File]::WriteAllBytes($tgaPath, $tgaBytes)

$svgOk = [VerifyShellThumb]::TryThumb($svgPath)
$ppmOk = [VerifyShellThumb]::TryThumb($ppmPath)
$tgaOk = [VerifyShellThumb]::TryThumb($tgaPath)
$unlockOk = $false
try {
    Remove-Item -Force $svgPath, $ppmPath, $tgaPath -ErrorAction Stop
    Remove-Item -Force $thDir -ErrorAction Stop
    $unlockOk = -not (Test-Path $thDir)
} catch {
    $unlockOk = $false
}
"$svgOk,$ppmOk,$tgaOk,$unlockOk" | Set-Content -Path $resPath -Encoding ASCII
'@ | Set-Content -Path $thHelperPs1 -Encoding ASCII

$thSvgOk = $false; $thPpmOk = $false; $thTgaOk = $false; $thUnlockOk = $false
if (([System.Diagnostics.Process]::GetCurrentProcess().SessionId) -eq 0) {
    $thTask = "ZeroThumbVerifyS1Tmp"
    try {
        Unregister-ScheduledTask -TaskName $thTask -Confirm:$false -ErrorAction SilentlyContinue
        $act = New-ScheduledTaskAction -Execute "powershell.exe" -Argument "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$thHelperPs1`""
        $pr = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive -RunLevel Limited
        Register-ScheduledTask -TaskName $thTask -Action $act -Principal $pr -Force | Out-Null
        Start-ScheduledTask -TaskName $thTask
        for ($i = 0; $i -lt 30; $i++) {
            Start-Sleep -Milliseconds 500
            if ((Test-Path $thResultTxt) -and ((Get-Item $thResultTxt).Length -gt 0)) { break }
        }
    } finally {
        Unregister-ScheduledTask -TaskName $thTask -Confirm:$false -ErrorAction SilentlyContinue
    }
} else {
    & $thHelperPs1
}
if (Test-Path $thResultTxt) {
    $parts = (Get-Content -Path $thResultTxt -Raw).Trim().Split(",")
    if ($parts.Count -eq 4) {
        $thSvgOk = ($parts[0] -eq "True")
        $thPpmOk = ($parts[1] -eq "True")
        $thTgaOk = ($parts[2] -eq "True")
        $thUnlockOk = ($parts[3] -eq "True")
    }
}
Remove-Item -Force $thHelperPs1, $thResultTxt -ErrorAction SilentlyContinue
Write-Output "SHELL_THUMB_TEST: on=$thOn svg=$thSvgOk ppm=$thPpmOk tga=$thTgaOk unlocked=$thUnlockOk"

$p2 = Start-Process -FilePath "$repo\dist\Zero.exe" -ArgumentList "--disable-context-menu" -Wait -PassThru -NoNewWindow
$ctxOff = -not (Test-Path "HKCU:\Software\Classes\SystemFileAssociations\image\shell\ZeroViewer")
$capOff = -not (Test-Path "HKCU:\Software\Zero")
$thOff = -not (Test-Path "HKCU:\Software\Classes\CLSID\$thumbClsid")

$noStrayDll = @(Get-ChildItem -LiteralPath (Join-Path $repo "dist") -Filter "*.dll" -ErrorAction SilentlyContinue).Count -eq 0
Write-Output "CTX_MENU: enable=$($p1.ExitCode)/$ctxOn/$capOn disable=$($p2.ExitCode)/$ctxOff/$capOff thOff=$thOff"
Write-Output "NO_STRAY_DLL=$noStrayDll"

if (-not ($stillAlive -and $fileDeleted -and $dirDeleted -and $prefsOk -and $ctxOn -and $capOn -and $thOn -and $thSvgOk -and $thPpmOk -and $thTgaOk -and $thUnlockOk -and $ctxOff -and $capOff -and $thOff -and $noStrayDll -and $rem -eq 0)) {
    Write-Output "VERIFY_FAILED"
    exit 2
}
Write-Output "=== ALL_VERIFICATIONS_PASSED ==="
