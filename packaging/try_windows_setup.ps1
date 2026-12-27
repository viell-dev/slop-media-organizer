# Install the app as a user would, update it while it is open, go back to the older version, update
# it as the app itself does and remove it. Package is the unpacked .zip that has the same files as
# the installer. Older is the installer of another version, if there is one.
param(
    [Parameter(Mandatory)] [string] $Setup,
    [Parameter(Mandatory)] [string] $Package,
    [string] $Older = $Setup
)

$ErrorActionPreference = "Stop"
$folder = "$env:LOCALAPPDATA\Programs\Media Organizer"
$id = "io.github.viell_dev.MediaOrganizer"
$entry = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\${id}_is1"
$programs = [Environment]::GetFolderPath("Programs")
$shortcut = "Media Organizer.lnk"
if (Test-Path $entry) { throw "The app is installed already" }

function Invoke-Setup([string] $File) {
    $quiet = "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"
    $setup = Start-Process $File $quiet -Wait -PassThru
    if ($setup.ExitCode) { throw "$File ends with $($setup.ExitCode)" }
}

# The files in a folder, without those that only the installer has.
function Get-Hashes([string] $Folder) {
    $own = "^(installed-files\.txt|unins000\.\w+|share\\.*\\licenses\\inno-setup\\.*) "
    Get-ChildItem $Folder -Recurse -File | ForEach-Object {
        "$([IO.Path]::GetRelativePath($Folder, $_)) $((Get-FileHash $_).Hash)"
    } | Where-Object { $_ -notmatch $own }
}

function Assert-Installed([string[]] $Files) {
    $different = Compare-Object $Files (Get-Hashes $folder)
    if ($different) { throw "These files are not as they should be:`n$($different | Out-String)" }
    $shell = New-Object -ComObject Shell.Application
    $item = $shell.NameSpace($programs).ParseName($shortcut)
    if (-not $item -or $item.ExtendedProperty("System.AppUserModel.ID") -ne $id) {
        throw "The Start menu has no entry with the ID of the app"
    }
}

# Run the installer with the options in src/update/windows.rs, and close the app that it opens.
function Update-App([string] $File) {
    $options = "/SILENT", "/NORESTART", "`"/DIR=$folder`"",
        "`"/OPEN=$folder\bin\media-organizer.exe`""
    # Whoever runs this can have a library of their own.
    $data = Join-Path ([IO.Path]::GetTempPath()) (New-Guid)
    $own = @{ XDG_DATA_HOME = $data; XDG_CONFIG_HOME = $data }
    $setup = Start-Process $File $options -Environment $own -PassThru
    [void] $setup.Handle
    if (-not $setup.WaitForExit(120000)) { throw "$File waits for something" }
    if ($setup.ExitCode) { throw "$File ends with $($setup.ExitCode)" }
    $end = (Get-Date).AddSeconds(60)
    do {
        if ((Get-Date) -gt $end) { throw "The installer does not open the app" }
        Start-Sleep -Milliseconds 200
        $app = Get-Process media-organizer -ErrorAction Ignore | Select-Object -First 1
    } while ($app.MainWindowTitle -ne "Media Organizer")
    if ($app.Path -ne "$folder\bin\media-organizer.exe") { throw "This is another app: $($app.Path)" }
    [void] $app.Handle
    [void] $app.CloseMainWindow()
    if (-not $app.WaitForExit(10000) -or $app.ExitCode) { throw "The app does not close" }
}

$files = Get-Hashes (Resolve-Path $Package)
Invoke-Setup $Older
$olderFiles = Get-Hashes $folder
# This one is not from the installer.
Set-Content "$folder\bin\notes.txt" "Of the user"
$app = & "$PSScriptRoot/start_windows_app.ps1" $folder -KeepOpen
Invoke-Setup $Setup
if (-not $app.HasExited -or $app.ExitCode) { throw "The installer does not close the app" }
Remove-Item "$folder\bin\notes.txt"
Assert-Installed $files
& "$PSScriptRoot/start_windows_app.ps1" $folder

if ($Older -ne $Setup) {
    Invoke-Setup $Older
    Assert-Installed $olderFiles
    Update-App $Setup
    Assert-Installed $files
}

$app = & "$PSScriptRoot/start_windows_app.ps1" $folder -KeepOpen
Invoke-Setup "$folder\unins000.exe"
if (-not $app.HasExited -or $app.ExitCode) { throw "Removing the app does not close it" }
$left = $folder, $entry, "$programs\$shortcut" | Where-Object { Test-Path $_ }
if ($left) { throw "This is left of the app: $($left -join ', ')" }
