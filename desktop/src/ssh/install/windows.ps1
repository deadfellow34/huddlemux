# The same as unix.sh for Windows PowerShell 5.1. $n, the length, and $w, the version, are
# set in front of it. install.rs makes one line of it, so every line ends as a whole command.
# The encoded line has to fit into the 8191 characters that cmd.exe takes.
$ErrorActionPreference='Stop';$ProgressPreference='SilentlyContinue';
$t=$null;
function Say($h){$h.v=1;[Console]::Out.WriteLine((ConvertTo-Json $h -Compress))};
# The console may have any code page. Without the c, a Turkish i without its dot is an I.
function Plain($s){$s -creplace '[^A-Za-z0-9 .+\\/:_()~-]','?'};
function Ver($p){try{"$($null|& $p --version 2>$null|Select -First 1)"}catch{''}};
function Look{Get-Command huddlemux -CommandType Application -EA 0|Select -First 1};
function Drop($p){if($p){rm -LiteralPath $p -Force -EA 0}};
function Mine($x){if(Test-Path -LiteralPath $x){
if((gi -LiteralPath $x -Force).Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'link'};
if($own -notcontains (Get-Acl -LiteralPath $x).GetOwner([Security.Principal.SecurityIdentifier]).Value){throw 'owner'}
}};
function Aside{[IO.Directory]::GetFiles($d,'huddlemux-old-*.exe')|Sort};
try{
$b=$env:LOCALAPPDATA;
if(-not $b -or -not [IO.Path]::IsPathRooted($b)){throw 'home'};
if(-not [Environment]::Is64BitOperatingSystem){throw 'cpu'};
# What an administrator makes belongs to the group of the administrators.
$own=@([Security.Principal.WindowsIdentity]::GetCurrent().User.Value,'S-1-5-18','S-1-5-32-544');
$d="$b\Programs\Huddlemux CLI\bin";$to="$d\huddlemux.exe";
foreach($x in "$b\Programs","$b\Programs\Huddlemux CLI",$d){Mine $x};
[void][IO.Directory]::CreateDirectory($d);
# A try that was killed between the two renames below left the old one under its other name.
# It may be the only one that works, so it goes back before anything else.
if(-not(Test-Path -LiteralPath $to)){Aside|Select -Last 1|%{[IO.File]::Move($_,$to)}};
Mine $to;
if([IO.Directory]::Exists($to)){throw 'owner'};
foreach($x in [IO.Directory]::GetFiles($d,'huddlemux-*.part.exe')){Drop $x};
$old='';$also='';$re='^(huddlemux|ortak) [0-9]+\.[0-9]+\.[0-9]+';
if(Test-Path -LiteralPath $to){$old=Ver $to;if($old -cnotmatch $re){throw 'other'}};
$f=Look;if($f){$also=Ver $f.Source};
$t="$d\huddlemux-$([guid]::NewGuid()).part.exe";
$s=[IO.File]::Open($t,'CreateNew','Write','None');
try{
Say @{ready=Plain $old;found=Plain $also};
$i=[Console]::OpenStandardInput();$a=New-Object byte[] 65536;$left=$n;
while($left -gt 0){$r=$i.Read($a,0,[Math]::Min($left,65536));if($r -le 0){break};$s.Write($a,0,$r);$left-=$r}
}finally{$s.Dispose()};
if($left){throw 'short'};
if((Ver $t) -cne "huddlemux $w"){throw 'runs'};
# A program that runs cannot be overwritten, but it can get another name. The names sort by time.
$o=$null;
if(Test-Path -LiteralPath $to){$o="$d\huddlemux-old-$([DateTime]::UtcNow.Ticks).exe";[IO.File]::Move($to,$o)};
for($k=0;$t;$k++){
try{[IO.File]::Move($t,$to);$t=$null}catch{
if($k -gt 20){if($o){try{[IO.File]::Move($o,$to)}catch{throw 'lost'}};throw 'write'};
sleep -m 100}
};
# Refresh managed aliases only. A new installation needs just hmux.
foreach($x in 'hmux','ortak'){try{
$p="$d\$x.exe";Mine $p;$e=[IO.File]::Exists($p);
if(($e -and (Ver $p) -cmatch $re) -or (!$e -and $x -eq 'hmux')){[IO.File]::Copy($to,$p,$e)}}catch{}};
# Only now is none of them needed. One that still runs stays until another time.
Aside|%{Drop $_};
$f=Look;$first='';
if($f -and (Ver $f.Source) -cne "huddlemux $w"){$first=$f.Source};
Say @{done=$true;first=Plain $first}
}catch{
Drop $t;
$m="$($_.Exception.Message)";
if('home','cpu','link','owner','other','short','runs','lost' -cnotcontains $m){$m='write'};
Say @{wrong=$m};
exit 1
}
