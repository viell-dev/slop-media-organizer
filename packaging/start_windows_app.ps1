# Start the app in a folder as a user would, add a folder to the library, and close the app again.
# Then convert songs with the FFmpeg that is there. With KeepOpen, leave the app open and return its
# process.
param([Parameter(Mandatory)] [string] $Folder, [switch] $KeepOpen)

$ErrorActionPreference = "Stop"
$program = "$Folder/bin/media-organizer.exe"
if ((Get-Item $program).VersionInfo.ProductName -ne "Media Organizer") {
    throw "The program has no name, and so no icon"
}
# Whoever runs this can have a library of their own.
$data = Join-Path ([IO.Path]::GetTempPath()) (New-Guid)
$own = @{ XDG_DATA_HOME = $data; XDG_CONFIG_HOME = $data }
$songs = Resolve-Path "$PSScriptRoot/../tests/fixtures"

# The libraries that the app was built with are not to help it, and neither is their FFmpeg.
function Invoke-Alone([scriptblock] $Block) {
    $path = $env:PATH
    try {
        $env:PATH = "$env:SystemRoot\System32"
        & $Block
    } finally {
        $env:PATH = $path
    }
}

function Start-App([string] $Music) {
    $options = $Music ? @{ ArgumentList = "`"$Music`"" } : @{}
    $app = Invoke-Alone {
        Start-Process $program @options -Environment $own -NoNewWindow -PassThru
    }
    # Without this, PowerShell does not know the exit code later.
    [void] $app.Handle
    $app
}

function Invoke-FFmpeg([string[]] $Options) {
    Invoke-Alone { & "$Folder/bin/ffmpeg.exe" -nostdin -v error -xerror @Options }
    if ($LASTEXITCODE) { throw "FFmpeg ends with $LASTEXITCODE after $Options" }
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
$second = Start-App $songs
if (-not $second.WaitForExit(10000) -or $second.ExitCode) { throw "Another start does not end" }
if ($app.WaitForExit(5000)) { throw "The app does not get along with the files" }
[void] $app.CloseMainWindow()
if (-not $app.WaitForExit(10000) -or $app.ExitCode) { throw "The window does not close" }
$index = Get-Content -Raw "$data/media-organizer/library.sqlite3"
if (-not $index.Contains("tone.flac")) { throw "The app does not list the files" }

Invoke-FFmpeg "-i", "$songs/tone.wav", "-c:a", "flac", "$data/tone.flac"
$before = Invoke-FFmpeg "-i", "$songs/tone.wav", "-f", "md5", "-"
$after = Invoke-FFmpeg "-i", "$data/tone.flac", "-f", "md5", "-"
if ($before -ne $after) { throw "The FLAC file has other sound: $before, $after" }
Invoke-FFmpeg "-i", "$songs/tone.m4a", "-c:a", "libmp3lame", "-ar", "48000", "$data/tone.mp3"
Invoke-FFmpeg "-i", "$data/tone.mp3", "-f", "null", "-"
