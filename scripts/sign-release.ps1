<#
Signs a draft release on this PC and, with -Publish, makes it public (decision D4).

  .\scripts\sign-release.ps1 -Tag v2.0.0 -Key D:\keys\lintel-2027a.key
  .\scripts\sign-release.ps1 -Tag v2.0.0 -Key D:\keys\lintel-2027a.key -Publish

It downloads the draft that GitHub Actions made, checks every file against manifest.json,
asks for the passphrase, signs, checks the signature with the keys built into Lintel, and
uploads manifest.sig alone. The private key and its passphrase never leave this PC.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^v\d+\.\d+\.\d+$')][string]$Tag,
    [Parameter(Mandatory)][ValidateScript({ Test-Path $_ -PathType Leaf })][string]$Key,
    [string]$Repo = 'TarekAboElftuoh/Lintel',
    [switch]$Publish
)
$ErrorActionPreference = 'Stop'
$Key = (Resolve-Path $Key).Path
$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path ([IO.Path]::GetTempPath()) "lintel-release-$Tag-$([Guid]::NewGuid().ToString('N'))"

function Invoke-Checked([string]$What, [scriptblock]$Run) {
    & $Run
    if ($LASTEXITCODE -ne 0) { throw "$What failed" }
}

# The GNU toolchain needs dlltool, which a plain PowerShell does not find.
if (-not (Get-Command dlltool -ErrorAction Ignore)) { $env:PATH += ';C:\msys64\mingw64\bin' }
if (-not (Get-Command dlltool -ErrorAction Ignore)) { throw 'MinGW was not found in C:\msys64\mingw64\bin' }

New-Item -ItemType Directory $dir | Out-Null
Push-Location $root
try {
    # Built from this checkout, so it trusts the keys that are committed here.
    Invoke-Checked 'Building lintel-sign' { cargo +stable-x86_64-pc-windows-gnu build -p lintel-sign --release --locked }
    $sign = Join-Path $root 'target\release\lintel-sign.exe'

    $draft = gh release view $Tag --repo $Repo --json isDraft --jq .isDraft
    if ($LASTEXITCODE -ne 0) { throw "There is no release $Tag" }
    if ($draft -ne 'true') { throw "$Tag is public already; only a draft is signed" }

    Invoke-Checked 'Downloading the draft' { gh release download $Tag --repo $Repo --dir $dir }
    $version = (Get-Content -Raw (Join-Path $dir 'manifest.json') | ConvertFrom-Json).version
    if ("v$version" -ne $Tag) { throw "manifest.json is for $version, not for $Tag" }
    # Never the one that came with the download.
    Remove-Item (Join-Path $dir 'manifest.sig') -ErrorAction Ignore

    Invoke-Checked 'Signing' { & $sign sign --key $Key --dir $dir }
    Invoke-Checked 'Checking the signature' { & $sign verify --dir $dir }
    Invoke-Checked 'Uploading manifest.sig' {
        gh release upload $Tag (Join-Path $dir 'manifest.sig') --repo $Repo --clobber
    }
    if ($Publish) {
        Invoke-Checked 'Publishing' { gh release edit $Tag --repo $Repo --draft=false --latest }
        Write-Host "$Tag is public and signed."
    } else {
        Write-Host "$Tag is signed and still a draft. Run again with -Publish to make it public."
    }
} finally {
    Pop-Location
    Remove-Item -Recurse -Force $dir -ErrorAction Ignore
}
