# User-scoped portable fallback. Compatible with Windows PowerShell 5.1.
[CmdletBinding()]
param([switch]$CliOnly, [switch]$DesktopOnly, [switch]$NoWait)
$ErrorActionPreference = 'Stop'
$phase = 'Hazirlik'
$code = 1
$changes = New-Object System.Collections.ArrayList
$envKey = $null
$log = $null
function Write-HuddlemuxResult([string]$Line) {
    foreach ($base in @($env:LOCALAPPDATA, [IO.Path]::GetTempPath())) {
        try {
            $dir = [IO.Directory]::CreateDirectory((Join-Path $base 'Huddlemux\Logs'))
            $file = Join-Path $dir.FullName 'setup.log'
            [IO.File]::AppendAllText($file, "$(Get-Date -Format s) $Line" + [Environment]::NewLine)
            $script:log = $file
            return
        } catch { continue }
    }
}
function Add-HuddlemuxFile([string]$Source,[string]$Target,[string]$ShortcutTarget) {
    $parent = [IO.Path]::GetDirectoryName($Target)
    [void][IO.Directory]::CreateDirectory($parent)
    if ($Source -and [IO.Path]::GetFullPath($Source) -eq [IO.Path]::GetFullPath($Target)) { throw 'SELF' }
    $tmp = Join-Path $parent ([Guid]::NewGuid().ToString() + [IO.Path]::GetExtension($Target))
    $row = [pscustomobject]@{ Target=$Target; Temp=$tmp; Backup="$tmp.bak"; Moved=$false; Placed=$false; Hash=''; Original='' }
    [void]$changes.Add($row)
    if ([IO.File]::Exists($Target)) {
        $f = [IO.File]::Open($Target, 'Open','ReadWrite','None')
        $f.Dispose()
        $row.Original = (Get-FileHash -LiteralPath $Target).Hash
    }
    if ($Source) {
        [IO.File]::Copy($Source,$tmp)
        if ((Get-FileHash -LiteralPath $Source).Hash -ne (Get-FileHash -LiteralPath $tmp).Hash) { throw 'VERIFY' }
    } else {
        $shell = New-Object -ComObject WScript.Shell
        $shortcut = $shell.CreateShortcut($tmp)
        $shortcut.TargetPath = $ShortcutTarget
        $shortcut.WorkingDirectory = [IO.Path]::GetDirectoryName($ShortcutTarget)
        $shortcut.Save()
    }
    $row.Hash = (Get-FileHash -LiteralPath $tmp).Hash
}
try {
    if ($CliOnly -and $DesktopOnly) { throw 'FLAGS' }
    if (-not [Environment]::Is64BitOperatingSystem) { throw 'X64' }
    $base = [Environment]::GetFolderPath('LocalApplicationData')
    $programs = Join-Path $base 'Programs'
    $bin = Join-Path $programs 'Huddlemux CLI\bin'
    $legacyBin = Join-Path $programs 'Ortak CLI\bin'
    $cli = Join-Path $bin 'huddlemux.exe'
    $cliTargets = @($cli, (Join-Path $bin 'hmux.exe'))
    $legacyAlias = Join-Path $bin 'ortak.exe'
    $legacyCli = Join-Path $legacyBin 'ortak.exe'
    if ([IO.File]::Exists($legacyAlias) -or [IO.File]::Exists($legacyCli)) {
        $cliTargets += $legacyAlias
    }
    $desktop = Join-Path $programs 'Huddlemux Desktop\huddlemux-desktop.exe'
    $sourceCli = Join-Path $PSScriptRoot 'huddlemux.exe'
    $sourceGui = Join-Path $PSScriptRoot 'huddlemux-desktop.exe'
    $phase = 'Paket ve bos alan'
    $required = 1048576
    foreach ($file in @($sourceCli,$sourceGui)) {
        if (($DesktopOnly -and $file -eq $sourceCli) -or ($CliOnly -and $file -eq $sourceGui)) { continue }
        if (-not [IO.File]::Exists($file)) { throw 'MISSING' }
        $copies = if ($file -eq $sourceCli) { $cliTargets.Count } else { 1 }
        $required += (Get-Item -LiteralPath $file).Length * $copies
    }
    if ([IO.DriveInfo]::new([IO.Path]::GetPathRoot($base)).AvailableFreeSpace -lt $required) { throw 'SPACE' }
    if (-not $DesktopOnly) {
        $phase = 'CLI hazirlama'
        foreach ($target in $cliTargets) { Add-HuddlemuxFile $sourceCli $target '' }
    }
    if (-not $CliOnly) {
        $phase = 'Masaustu hazirlama'
        Add-HuddlemuxFile $sourceGui $desktop ''
        $phase = 'Baslat kisayolu'
        Add-HuddlemuxFile '' (Join-Path ([Environment]::GetFolderPath('Programs')) 'Huddlemux Desktop.lnk') $desktop
    }
    $phase = 'Dosyalar'
    foreach ($row in $changes) {
        if ($row.Original) {
            if ((Get-FileHash -LiteralPath $row.Target).Hash -ne $row.Original) { throw 'CHANGED' }
            [IO.File]::Move($row.Target,$row.Backup)
            $row.Moved=$true
        }
        [IO.File]::Move($row.Temp,$row.Target)
        $row.Placed=$true
    }
    if (-not $DesktopOnly) {
        $phase = 'CLI surumu'
        $version = & $cli --version
        if ($LASTEXITCODE -ne 0 -or "$version".Trim().Split('+')[0] -ne 'huddlemux 0.23.2') { throw 'VERIFY' }
        $phase = 'Kullanici PATH'
        $envKey = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
        $opt = [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames
        $old = [string]$envKey.GetValue('Path','',$opt)
        $kind = if ($envKey.GetValueNames() -contains 'Path') { $envKey.GetValueKind('Path') } else { [Microsoft.Win32.RegistryValueKind]::ExpandString }
        $parts = @($old.Split(';') | Where-Object {
            $t = $_.Trim().Trim('"').TrimEnd('\')
            $t -ne $bin -and $t -ne $legacyBin
        })
        $new = if ($old) { ($parts + $bin) -join ';' } else { $bin }
        if ($old -ne [string]$envKey.GetValue('Path','',$opt)) { throw 'CHANGED' }
        if ($new -ne $old) { $envKey.SetValue('Path',$new,$kind) }
        try {
            if (-not ('Huddlemux.EnvChange' -as [type])) {
                Add-Type -Namespace Huddlemux -Name EnvChange -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("user32.dll", CharSet=System.Runtime.InteropServices.CharSet.Unicode)]
public static extern System.IntPtr SendMessageTimeout(System.IntPtr h, uint m, System.IntPtr w, string s, uint f, uint ms, out System.UIntPtr result);
'@
            }
            $result=[UIntPtr]::Zero
            [void][Huddlemux.EnvChange]::SendMessageTimeout([IntPtr]65535,26,[IntPtr]::Zero,'Environment',2,1000,[ref]$result)
        } catch { Write-Warning 'PATH kaydedildi. Oturumu yeniden acin.' }
        Remove-Item -LiteralPath $legacyCli -Force -ErrorAction SilentlyContinue
    }
    if (-not $CliOnly) {
        Remove-Item -LiteralPath (Join-Path $programs 'Ortak Desktop\ortak-desktop.exe') -Force -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath (Join-Path ([Environment]::GetFolderPath('Programs')) 'Ortak Desktop.lnk') -Force -ErrorAction SilentlyContinue
        # The entries of the earlier name would start a program that is gone.
        try {
            foreach ($menu in @('Software\Classes\Directory\shell\Ortak','Software\Classes\Directory\Background\shell\Ortak')) {
                Remove-Item -LiteralPath "HKCU:\$menu" -Recurse -Force -ErrorAction SilentlyContinue
            }
            $run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
            $said = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
            $names = (Get-Item -LiteralPath $run -ErrorAction SilentlyContinue).Property
            if ($names -contains 'Ortak') {
                if ($names -notcontains 'Huddlemux') {
                    # The user can have switched it off in the task manager. It stays off.
                    $state = (Get-ItemProperty -LiteralPath $said -ErrorAction SilentlyContinue).Ortak
                    if ($state -is [byte[]]) { Set-ItemProperty -LiteralPath $said -Name 'Huddlemux' -Value $state -Type Binary }
                    Set-ItemProperty -LiteralPath $run -Name 'Huddlemux' -Value "`"$desktop`" --startup"
                }
                Remove-ItemProperty -LiteralPath $run -Name 'Ortak' -ErrorAction SilentlyContinue
                Remove-ItemProperty -LiteralPath $said -Name 'Ortak' -ErrorAction SilentlyContinue
            }
        } catch { Write-Warning 'Windows baslangic tercihi tasinamadi.' }
    }
    $code = 0
    Write-Host "Huddlemux 0.23.2 kuruldu. $programs"
    Write-HuddlemuxResult 'Kurulum tamamlandi. Kod 0'
} catch {
    $reason = switch ($_.Exception.Message) {
        'FLAGS' {'-CliOnly ve -DesktopOnly birlikte kullanilamaz.'}
        'X64' {'Windows x64 gerekli.'}
        'MISSING' {'Paket eksik. ZIP dosyasini tekrar indirip Tumunu ayikla.'}
        'SELF' {'Hedef ve kaynak ayni. Paketi farkli bir klasore ayikla.'}
        'VERIFY' {'Surum kontrolu basarisiz. Paketi yeniden indir.'}
        'SPACE' {'Bos alan yetersiz.'}
        'CHANGED' {'Hedef degisti. Yeniden dene.'}
        default {'Huddlemux uygulamalarini kapatip yeniden dene. Yazma iznini ve dosya kilidini kontrol et.'}
    }
    $code=10
    $line=$_.InvocationInfo.ScriptLineNumber
    $status=$_.Exception.HResult
    Write-HuddlemuxResult "Durdu. $phase. Kod $code / $status. Satir $line. $reason"
    Write-Host "Kurulum durdu. $phase. Kod $code / $status. Satir $line. $reason" -ForegroundColor Red
    if ($log) { Write-Host "Gunluk $log" }
    $changes.Reverse()
    foreach ($row in $changes) {
        try {
            if ($row.Placed -and [IO.File]::Exists($row.Target) -and (Get-FileHash -LiteralPath $row.Target).Hash -eq $row.Hash) { [IO.File]::Delete($row.Target) }
            if ($row.Moved -and -not [IO.File]::Exists($row.Target)) { [IO.File]::Move($row.Backup,$row.Target) }
        } catch { Write-Warning 'Geri yukleme tamamlanamadi. Yedek korundu.' }
    }
} finally {
    if ($envKey) { $envKey.Dispose() }
    foreach ($row in $changes) {
        Remove-Item -LiteralPath $row.Temp -Force -ErrorAction SilentlyContinue
        if ($code -eq 0) { Remove-Item -LiteralPath $row.Backup -Force -ErrorAction SilentlyContinue }
    }
    if (-not $NoWait -and $code -ne 0 -and [Environment]::UserInteractive -and -not [Console]::IsInputRedirected) {
        try { [void](Read-Host 'Kapatmak icin Enter') } catch {}
    }
}
exit $code
