<#
Builds the Rust core for Android and puts it where Gradle packages it, as release.yml does.

  .\scripts\build-jni.ps1
#>
$ErrorActionPreference = 'Stop'
$sdk = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { 'C:\Android\sdk' }
$ndk = Join-Path $sdk 'ndk\26.1.10909125\toolchains\llvm\prebuilt\windows-x86_64\bin'
$clang = Join-Path $ndk 'aarch64-linux-android24-clang.cmd'
if (-not (Test-Path $clang)) { throw "NDK 26.1.10909125 was not found in $sdk" }
if (-not (Get-Command dlltool -ErrorAction Ignore)) { $env:PATH = "C:\msys64\mingw64\bin;$env:PATH" }
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = $clang
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_AR = Join-Path $ndk 'llvm-ar.exe'
$env:CC_aarch64_linux_android = $clang
$env:AR_aarch64_linux_android = Join-Path $ndk 'llvm-ar.exe'
$env:RUSTFLAGS = '-C link-arg=-Wl,-z,max-page-size=16384'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    cargo +stable-x86_64-pc-windows-gnu build -p lintel-jni --target aarch64-linux-android --profile release-android --locked
    if ($LASTEXITCODE -ne 0) { throw 'Building liblintel_jni.so failed' }
    $to = New-Item -ItemType Directory -Force 'android\app\src\main\jniLibs\arm64-v8a'
    $library = Copy-Item 'target\aarch64-linux-android\release-android\liblintel_jni.so' $to -PassThru
    # A copy keeps the old time, and an unchanged build is as good as a new one.
    $library.LastWriteTime = Get-Date
} finally {
    Pop-Location
}
