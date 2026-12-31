# Install the app as a user would, update it while it is open and while another program uses files
# of it, also without success, go back to the older version, update it as the app itself does and
# remove it. Package is the unpacked .zip that has the same files as the installer. Older is the
# installer of another version, if there is one.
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
$type = "MediaOrganizer.File"
if (Test-Path $entry) { throw "The app is installed already" }

function Invoke-Setup([string] $File, [switch] $Fails) {
    $quiet = "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"
    $setup = Start-Process $File $quiet -Wait -PassThru
    if ([bool] $setup.ExitCode -ne $Fails) { throw "$File ends with $($setup.ExitCode)" }
}

# The files in a folder, without those that only the installer has.
function Get-Hashes([string] $Folder) {
    $own = "^(bin\\is-\w+\.old|installed-files\.txt|unins000\.\w+|share\\.*\\licenses\\inno-setup\\.*) "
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

# Have another program use the gdbus.exe that the app has started, as any program with GLib does.
function Start-Other {
    $said = New-TemporaryFile
    $options = "monitor", "--session", "--dest", "org.example.Other"
    $other = Start-Process "$Package\bin\gdbus.exe" $options -PassThru -NoNewWindow `
        -RedirectStandardOutput $said
    $end = (Get-Date).AddSeconds(10)
    while (-not (Get-Item $said).Length) {
        if ((Get-Date) -gt $end) { throw "The other program does not start" }
        Start-Sleep -Milliseconds 100
    }
    $other
}

# The files that were in use during an update, and that the next one is to delete.
function Get-Renamed { (Get-ChildItem "$folder\bin\is-*.old").Name }

# The app is offered under Open with, is in the list of Default apps, and is the default for nothing.
function Assert-Offered {
    $command = "`"$folder\bin\media-organizer.exe`" `"%1`""
    $classes = "HKCU:\Software\Classes"
    foreach ($name in $type, "Applications\media-organizer.exe") {
        $open = Get-Item "$classes\$name\shell\open"
        if ($open.OpenSubKey("command").GetValue("") -ne $command) { throw "$name does not open the app" }
        if ($open.GetValue("MultiSelectModel") -ne "Player") { throw "$name opens few files at once" }
    }
    $registered = Get-Item "HKCU:\Software\RegisteredApplications"
    $files = Get-Item "HKCU:\$($registered.GetValue("Media Organizer"))\FileAssociations"
    if ($files.Property -notcontains ".flac" -or $files.Property -notcontains ".mp+") {
        throw "Default apps does not list the types of the app: $($files.Property)"
    }
    foreach ($extension in $files.Property) {
        $class = Get-Item "$classes\$extension"
        $default = $class.GetValue('')
        if ($default) { throw "$extension has another default: $default" }
        if ($class.OpenSubKey("OpenWithProgids").GetValueNames() -notcontains $type) {
            throw "The app is not offered for $extension"
        }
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
    # The installer only ends once the app shows, which is in front then.
    $app = Get-Process media-organizer -ErrorAction Ignore | Select-Object -First 1
    if ($app.MainWindowTitle -ne "Media Organizer") { throw "The installer does not open the app" }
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
$other = Start-Other
# If a later file cannot be replaced, those in use get their names back, as the app needs them.
$names = (Get-ChildItem $folder -Recurse -File).FullName
$locked = [IO.File]::OpenRead("$folder\share\doc\media-organizer\licenses\inno-setup\license.txt")
Invoke-Setup $Setup -Fails
$locked.Close()
$different = Compare-Object $names (Get-ChildItem $folder -Recurse -File).FullName
if ($different) { throw "An update that fails changes the files:`n$($different | Out-String)" }
Invoke-Setup $Setup
if (-not $app.HasExited -or $app.ExitCode) { throw "The installer does not close the app" }
Remove-Item "$folder\bin\notes.txt"
Assert-Installed $files
$renamed = Get-Renamed
if (-not $renamed) { throw "The installer has not renamed the files in use" }
Invoke-Setup $Setup
Assert-Installed $files
if (Compare-Object $renamed (Get-Renamed)) { throw "The files in use are not the same as before" }
Stop-Process $other
# Theirs ends some seconds later.
Get-Process gdbus -ErrorAction Ignore | Wait-Process -Timeout 20
Invoke-Setup $Setup
Assert-Installed $files
if (Get-Renamed) { throw "The installer leaves files that are no longer in use" }
Assert-Offered
& "$PSScriptRoot/start_windows_app.ps1" $folder

if ($Older -ne $Setup) {
    Invoke-Setup $Older
    Assert-Installed $olderFiles
    Update-App $Setup
    Assert-Installed $files
    Assert-Offered
}

# This is as an update leaves a file that was in use.
Set-Content "$folder\bin\is-0123456789.old" "Renamed"
$app = & "$PSScriptRoot/start_windows_app.ps1" $folder -KeepOpen
Invoke-Setup "$folder\unins000.exe"
if (-not $app.HasExited -or $app.ExitCode) { throw "Removing the app does not close it" }
$left = @($folder, $entry, "$programs\$shortcut", "HKCU:\Software\media-organizer" |
    Where-Object { Test-Path $_ })
# Windows keeps the names of programs that it has shown under Local Settings.
$classes = Get-ChildItem HKCU:\Software\Classes | Where-Object PSChildName -ne "Local Settings"
$left += @($classes) + @($classes | Get-ChildItem -Recurse) |
    Where-Object { "$($_.Name) $($_.Property)" -match "$type|media-organizer\.exe" }
$registered = Get-Item HKCU:\Software\RegisteredApplications -ErrorAction Ignore
$left += $registered.Property | Where-Object { $_ -eq "Media Organizer" }
if ($left) { throw "This is left of the app: $($left -join ', ')" }
