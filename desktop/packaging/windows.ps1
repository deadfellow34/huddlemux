param(
    [string]$Binary = "$PSScriptRoot\..\target\release\huddlemux-desktop.exe",
    [string]$CliBinary = "$PSScriptRoot\..\..\target\release\huddlemux.exe",
    # The terminal apps of the other systems, which the window can put on other computers.
    # A package needs them, or -NoFar says that it goes without.
    [string]$FarDir = $(if ($env:HUDDLEMUX_FAR_DIR) { $env:HUDDLEMUX_FAR_DIR } else { $env:ORTAK_FAR_DIR }),
    [switch]$NoFar,
    [switch]$Install
)
$ErrorActionPreference = 'Stop'
$ready = $PSBoundParameters.ContainsKey('Binary')
if ($FarDir -and $ready) { throw '-Binary hazir bir penceredir, sonradan program eklenemez. -FarDir (HUDDLEMUX_FAR_DIR) ile birlikte verme.' }
if ($FarDir -and $NoFar) { throw '-NoFar ile -FarDir (HUDDLEMUX_FAR_DIR) birlikte verilemez.' }
if (-not $FarDir -and -not $NoFar) { throw 'Uzak bilgisayarlar icin programlar verilmedi. -FarDir ile klasorunu goster ya da onlarsiz paket icin -NoFar yaz.' }
$version = '0.21.0'
$dest = [IO.Directory]::CreateDirectory("$PSScriptRoot\..\..\dist").FullName
$temp = Join-Path ([IO.Path]::GetTempPath()) ("huddlemux-$version-" + [guid]::NewGuid())
$out = [IO.Directory]::CreateDirectory("$temp\windows-x64").FullName
$oldCli = $env:HUDDLEMUX_CLI
$oldGui = $env:HUDDLEMUX_DESKTOP
$oldFar = $env:HUDDLEMUX_FAR_DIR
try {
    # packaging/far.rs packs them while the window is built, and stops when one is missing.
    if ($FarDir) {
        $env:HUDDLEMUX_FAR_DIR = (Resolve-Path -LiteralPath $FarDir).Path
        Copy-Item -LiteralPath $CliBinary -Destination "$env:HUDDLEMUX_FAR_DIR\huddlemux-windows-x64.exe" -Force
        cargo build --manifest-path "$PSScriptRoot\..\Cargo.toml" --release --locked
        if ($LASTEXITCODE) { throw "Pencere derlenemedi" }
    }
    Copy-Item -LiteralPath $CliBinary -Destination "$out\huddlemux.exe"
    Copy-Item -LiteralPath $Binary -Destination "$out\huddlemux-desktop.exe"
    foreach ($name in 'install-windows.ps1','Kur.cmd','Tani.cmd','BENI-OKU.txt') {
        $encoding = if ($name -eq 'BENI-OKU.txt') { [Text.Encoding]::UTF8 } else { [Text.Encoding]::ASCII }
        $text = [IO.File]::ReadAllText("$PSScriptRoot\$name").Replace("`r`n","`n").Replace("`n","`r`n")
        [IO.File]::WriteAllText("$out\$name",$text,$encoding)
    }
    $env:HUDDLEMUX_CLI = "$out\huddlemux.exe"
    $env:HUDDLEMUX_DESKTOP = "$out\huddlemux-desktop.exe"
    $installer = "$PSScriptRoot\..\installer"
    cargo build --manifest-path "$installer\Cargo.toml" --target-dir "$installer\target" --release --locked
    if ($LASTEXITCODE) { throw "Kurucu derlenemedi" }
    $setup = "$dest\Huddlemux-Setup-$version-x64.exe"
    Copy-Item -LiteralPath "$installer\target\release\huddlemux-setup.exe" -Destination $setup -Force
    Compress-Archive -LiteralPath $out -DestinationPath "$dest\Huddlemux-Windows-x64.zip" -Force
    Get-FileHash -LiteralPath $setup,"$dest\Huddlemux-Windows-x64.zip"
    if ($Install) { Start-Process -FilePath $setup -Wait }
} finally {
    $env:HUDDLEMUX_CLI = $oldCli
    $env:HUDDLEMUX_DESKTOP = $oldGui
    $env:HUDDLEMUX_FAR_DIR = $oldFar
    Remove-Item -LiteralPath $temp -Recurse -Force
}
