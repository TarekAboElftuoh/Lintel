<#
Runs lintel-bench natively on an attached phone. It installs nothing, and removes
its files afterwards.

  .\scripts\bench-android.ps1                              crypto, disk, loopback, failover, idle
  .\scripts\bench-android.ps1 -PhoneAddress 192.168.1.20 -Kind wifi   one real lane, PC to phone
  .\scripts\bench-android.ps1 -PhoneAddress ... -Kind usb -ScreenOff  the same with the screen off
  .\scripts\bench-android.ps1 -FrameSeconds 20             frame times of the installed app, in front

Needs: MinGW on PATH, the Rust GNU toolchain with aarch64-linux-android, NDK 26.1.
#>
param(
    [string] $PhoneAddress,
    [ValidateSet('wifi', 'usb', 'direct')] [string] $Kind = 'wifi',
    [switch] $ScreenOff,
    [int] $FrameSeconds,
    [string] $Ndk = 'C:\Android\sdk\ndk\26.1.10909125',
    [string] $Adb = 'adb'
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$remote = '/data/local/tmp/lintel-bench-run'
$package = 'online.ta13.lintel'

function Invoke-Checked([string] $what, [scriptblock] $command) {
    & $command
    if ($LASTEXITCODE -ne 0) { throw "$what failed with exit code $LASTEXITCODE" }
}

$attached = @(& $Adb devices | Select-Object -Skip 1 | Where-Object { $_ -match '\tdevice$' })
if ($attached.Count -ne 1) { throw "Attach exactly one phone with USB debugging on. Found: $($attached.Count)" }

if ($FrameSeconds -gt 0) {
    $debuggable = (& $Adb shell dumpsys package $package) -match 'DEBUGGABLE'
    Write-Host "Installed build: $(if ($debuggable) { 'DEBUG, numbers are pessimistic' } else { 'release' })"
    Invoke-Checked 'gfxinfo reset' { & $Adb shell dumpsys gfxinfo $package reset | Out-Null }
    Start-Sleep -Seconds $FrameSeconds
    & $Adb shell dumpsys gfxinfo $package | Select-String 'Total frames|Janky frames|percentile'
    & $Adb shell "top -b -n 1 -p `$(pidof $package) | tail -n 1"
    return
}

$bin = Join-Path $Ndk 'toolchains\llvm\prebuilt\windows-x86_64\bin'
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = Join-Path $bin 'aarch64-linux-android24-clang.cmd'
$cargo = @('+stable-x86_64-pc-windows-gnu', 'build', '--locked', '-p', 'lintel-bench')
Push-Location $root
$receiver = $null
$keys = Join-Path ([IO.Path]::GetTempPath()) "lintel-bench-$PID.keys"
try {
    Invoke-Checked 'phone build' { & cargo @cargo --profile release-android --target aarch64-linux-android }
    Invoke-Checked 'mkdir' { & $Adb shell "rm -rf $remote; mkdir -p $remote" }
    Invoke-Checked 'push' { & $Adb push target/aarch64-linux-android/release-android/lintel-bench "$remote/bench" | Out-Null }
    Invoke-Checked 'chmod' { & $Adb shell chmod 700 "$remote/bench" }
    # On some systems the temporary folder is not writable for a shell user.
    $run = "cd $remote && TMPDIR=$remote ./bench"
    if (-not $PhoneAddress) {
        foreach ($test in 'crypto', 'disk', 'loopback', 'failover', 'idle') {
            Write-Host "== $test"
            Invoke-Checked $test { & $Adb shell "$run $test $remote/data" }
        }
        return
    }

    Invoke-Checked 'PC build' { & cargo @cargo --release }
    $pc = Join-Path $root 'target\release\lintel-bench.exe'
    Invoke-Checked 'keygen' { & $pc keygen $keys }
    Invoke-Checked 'push' { & $Adb push $keys "$remote/keys" | Out-Null }
    # Makes the 1 GiB source file once, and shows what the PC's disk allows.
    $data = Join-Path ([IO.Path]::GetTempPath()) 'lintel-bench'
    Invoke-Checked 'disk' { & $pc disk $data }
    $port = 48799
    $receiver = Start-Process $Adb -PassThru -NoNewWindow -ArgumentList @(
        'shell', "`"$run recv keys ${PhoneAddress}:$port $Kind $remote/in`"")
    Start-Sleep -Seconds 2
    if ($ScreenOff) {
        & $Adb shell input keyevent KEYCODE_SLEEP
        Start-Sleep -Seconds 5
    }
    Invoke-Checked 'send' { & $pc send $keys "${PhoneAddress}:$port" $Kind (Join-Path $data 'source.bin') }
} finally {
    if ($receiver -and -not $receiver.WaitForExit(5000)) { $receiver.Kill() }
    & $Adb shell "rm -rf $remote"
    Remove-Item $keys -ErrorAction SilentlyContinue
    Pop-Location
}
