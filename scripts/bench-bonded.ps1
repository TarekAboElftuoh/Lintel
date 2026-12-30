<#
Times one transfer from this PC to an attached phone over several real lanes at
once, then compares SHA-256 on both ends. It installs nothing, uses throwaway
keys and removes its files. Build first:

  scripts\bench-android.ps1 builds the phone's lintel-bench; the PC side is
  cargo +stable-x86_64-pc-windows-gnu test --release -p lintel-app --lib --no-run

  .\scripts\bench-bonded.ps1 -TestExe target\release\deps\lintel_app-HASH.exe -Lanes usb
  ... -Lanes wifi,usb -PhoneAddress 192.168.1.20 -Runs 3
  ... -Lanes wifi,usb -Cut wifi     cuts that lane two seconds into the transfer

Bluetooth needs an app on the phone, so it is measured with the `drive` example.
#>
param(
    [Parameter(Mandatory)] [string] $TestExe,
    [Parameter(Mandatory)] [ValidateSet('wifi', 'usb')] [string[]] $Lanes,
    [string] $PhoneAddress,
    [ValidateSet('wifi', 'usb')] [string] $Cut,
    [int] $CutAfter = 2,
    [int] $Megabytes = 300,
    [int] $Runs = 1,
    [string] $Adb = 'adb'
)
$ErrorActionPreference = 'Stop'
if ('wifi' -in $Lanes -and -not $PhoneAddress) { throw 'Wi-Fi needs -PhoneAddress' }
$root = Split-Path $PSScriptRoot
$bench = Join-Path $root 'target\release\lintel-bench.exe'
$remote = '/data/local/tmp/lintel-bond-run'
$work = Join-Path ([IO.Path]::GetTempPath()) "lintel-bond-$PID"
$attached = @(& $Adb devices | Select-Object -Skip 1 | Where-Object { $_ -match '\tdevice$' })
if ($attached.Count -ne 1) { throw "Attach exactly one phone with USB debugging on. Found: $($attached.Count)" }
$serial = ($attached[0] -split '\t')[0]
New-Item -ItemType Directory $work | Out-Null
$file = Join-Path $work 'source.bin'

function Invoke-Checked([string] $what, [scriptblock] $command) {
    & $command
    if ($LASTEXITCODE -ne 0) { throw "$what failed with exit code $LASTEXITCODE" }
}

$receiver = $null
try {
    # Random bytes: nothing on the way can compress them.
    $random = [Security.Cryptography.RandomNumberGenerator]::Create()
    $out = [IO.File]::Create($file)
    $block = New-Object byte[] 1000000
    foreach ($n in 1..$Megabytes) { $random.GetBytes($block); $out.Write($block, 0, $block.Length) }
    $out.Close()
    $want = (Get-FileHash $file -Algorithm SHA256).Hash

    Invoke-Checked 'keygen' { & $bench keygen "$work\keys" }
    Invoke-Checked 'mkdir' { & $Adb shell "rm -rf $remote; mkdir -p $remote" }
    Invoke-Checked 'push' { & $Adb push "$root\target\aarch64-linux-android\release-android\lintel-bench" "$remote/bench" | Out-Null }
    Invoke-Checked 'push' { & $Adb push "$work\keys" "$remote/keys" | Out-Null }
    Invoke-Checked 'chmod' { & $Adb shell chmod 700 "$remote/bench" }

    $listen = $Lanes | ForEach-Object { if ($_ -eq 'usb') { 'usb@127.0.0.1:48802' } else { "wifi@${PhoneAddress}:48801" } }
    $dial = $Lanes | ForEach-Object {
        $lane = if ($_ -eq 'usb') { "usb@${serial}:48802" } else { "wifi@${PhoneAddress}:48801" }
        if ($_ -eq $Cut) { "$lane!$CutAfter" } else { $lane }
    }
    $env:LINTEL_HW_KEYS = "$work\keys"
    $env:LINTEL_HW_FILE = $file
    $env:LINTEL_HW_LANES = $dial -join ','
    foreach ($run in 1..$Runs) {
        $receiver = Start-Process $Adb -PassThru -WindowStyle Hidden -RedirectStandardOutput "$work\phone.log" -ArgumentList @(
            'shell', "`"cd $remote && TMPDIR=$remote ./bench bond keys in $($listen -join ' ')`"")
        Start-Sleep -Seconds 1
        & $TestExe hardware_transfer --ignored --nocapture | Select-String 'RESULT|down|cutting|panicked'
        if ($LASTEXITCODE -ne 0) { throw "the transfer failed: $(Get-Content "$work\phone.log" -Raw)" }
        if (-not $receiver.WaitForExit(10000)) { $receiver.Kill() }
        $got = (& $Adb shell "sha256sum $remote/in/source.bin").Split(' ')[0]
        if ($got -ne $want) { throw "SHA-256 differs: $want here, $got on the phone" }
        Write-Host "SHA-256 the same on both ends"
        & $Adb shell "rm -rf $remote/in"
    }
} finally {
    if ($receiver -and -not $receiver.HasExited) { $receiver.Kill() }
    & $Adb shell "pkill -f '[l]intel-bond-run'; rm -rf $remote"
    Remove-Item $work -Recurse -ErrorAction SilentlyContinue
    Remove-Item Env:LINTEL_HW_* -ErrorAction SilentlyContinue
}
