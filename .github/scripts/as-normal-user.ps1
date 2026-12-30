# Runs something as a new user without the rights of an administrator. The
# runners for Windows have them for everything, and Punch gives nobody a terminal
# then. Adds a user to the computer, so only for CI.
#
#   pwsh as-normal-user.ps1 node test/pair.ts ...
$ErrorActionPreference = 'Stop'
if ($env:CI -ne 'true') { throw 'this adds a user; only for CI' }

$folder = Join-Path $env:RUNNER_TEMP 'as-normal-user'
New-Item -ItemType Directory -Force $folder | Out-Null
Remove-Item "$folder\said", "$folder\code" -ErrorAction Ignore
# What is read and written: the repository, the pictures and this folder.
foreach ($it in $env:GITHUB_WORKSPACE, $env:RUNNER_TEMP) { icacls $it /grant '*S-1-5-32-545:(OI)(CI)M' /q | Out-Null }

$program = (Get-Command $args[0] -CommandType Application)[0].Source
$rest = ($args | Select-Object -Skip 1 | ForEach-Object { "`"$_`"" }) -join ' '
Set-Content "$folder\run.cmd" @"
@echo off
rem It starts with the variables of the user of the runner.
set "USERNAME=tester"
set "USERPROFILE=C:\Users\tester"
set "APPDATA=C:\Users\tester\AppData\Roaming"
set "LOCALAPPDATA=C:\Users\tester\AppData\Local"
set "TEMP=$folder"
set "TMP=$folder"
cd /d "$PWD"
"$program" $rest >"$folder\said" 2>&1
echo %errorlevel% >"$folder\code"
"@

# Nobody needs to know the password. The computer is gone after this job.
$secret = ConvertTo-SecureString "Aa1!$([guid]::NewGuid())" -AsPlainText -Force
if (Get-LocalUser tester -ErrorAction Ignore) { Set-LocalUser tester -Password $secret }
else {
  New-LocalUser tester -Password $secret | Out-Null
  Add-LocalGroupMember -SID S-1-5-32-545 -Member tester
}
$who = [pscredential]::new('tester', $secret)
$child = Start-Process "$folder\run.cmd" -Credential $who -LoadUserProfile -WorkingDirectory $folder -PassThru
if (-not $child.WaitForExit(600000)) { taskkill /T /F /PID $child.Id | Out-Null }
Get-Content "$folder\said"
if (-not (Test-Path "$folder\code")) { throw 'it took too long' }
exit [int](Get-Content "$folder\code")
