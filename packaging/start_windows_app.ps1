# Start the app in a folder as a user would, add a folder to the library, and close the app again.
# With KeepOpen, leave it open and return its process.
param([Parameter(Mandatory)] [string] $Folder, [switch] $KeepOpen)

$ErrorActionPreference = "Stop"
$program = "$Folder/bin/media-organizer.exe"
if ((Get-Item $program).VersionInfo.ProductName -ne "Media Organizer") {
    throw "The program has no name, and so no icon"
}
# Whoever runs this can have a library of their own.
$data = Join-Path ([IO.Path]::GetTempPath()) (New-Guid)
$own = @{ XDG_DATA_HOME = $data; XDG_CONFIG_HOME = $data }

function Start-App([string] $Music) {
    $options = $Music ? @{ ArgumentList = "`"$Music`"" } : @{}
    $path = $env:PATH
    try {
        # The libraries that it was built with are not to help it.
        $env:PATH = "$env:SystemRoot\System32"
        $app = Start-Process $program @options -Environment $own -NoNewWindow -PassThru
    } finally {
        $env:PATH = $path
    }
    # Without this, PowerShell does not know the exit code later.
    [void] $app.Handle
    $app
}

$app = Start-App
$end = (Get-Date).AddSeconds(60)
while ($app.MainWindowTitle -ne "Media Organizer") {
    if ($app.HasExited -or (Get-Date) -gt $end) { throw "There is no window" }
    Start-Sleep -Milliseconds 200
    $app.Refresh()
}
if ($KeepOpen) { return $app }
# Another start has that window show the folder, and ends.
$second = Start-App (Resolve-Path "$PSScriptRoot/../tests/fixtures")
if (-not $second.WaitForExit(10000) -or $second.ExitCode) { throw "Another start does not end" }
if ($app.WaitForExit(5000)) { throw "The app does not get along with the files" }
[void] $app.CloseMainWindow()
if (-not $app.WaitForExit(10000) -or $app.ExitCode) { throw "The window does not close" }
$index = Get-Content -Raw "$data/media-organizer/library.sqlite3"
if (-not $index.Contains("tone.flac")) { throw "The app does not list the files" }
