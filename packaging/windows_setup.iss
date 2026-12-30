; The installer for Windows, made with Inno Setup by package_windows.py, which defines:
; - Files: the folder with everything to install
; - Icon: the icon of the app
; - Version: the version of the app
; - Number: the version without the part after its hyphen

#define App "Media Organizer"
#define Program "media-organizer"
; Windows and later installers know the app by this, so it has to stay the same. src/windows.rs has
; it too.
#define Id "io.github.viell_dev.MediaOrganizer"
#define Licenses "share\doc\media-organizer\licenses"
; What the installer has put into the folder of the app. Later installers read it.
#define List "installed-files.txt"
#define Site "https://github.com/viell-dev/slop-media-organizer"
; The guide. Windows shows these addresses with the app in its list of installed apps.
#define Guide "https://viell-dev.github.io/slop-media-organizer"

[Setup]
AppId={#Id}
AppName={#App}
AppVersion={#Version}
AppPublisher=viell
AppPublisherURL={#Guide}/
AppSupportURL={#Guide}/reporting
AppUpdatesURL={#Site}/releases
VersionInfoVersion={#Number}
; Everything is only for the user who installs it, which takes no administrator.
PrivilegesRequired=lowest
DefaultDirName={autopf}\{#App}
DisableProgramGroupPage=yes
SetupArchitecture=x64
MinVersion=10.0.19045
; Windows would end the app without asking it, even while it saves. CloseApp does it instead.
CloseApplications=no
; Files that are replaced already do not come back, so half of an update would stay.
AllowCancelDuringInstall=no
SolidCompression=yes
Compression=lzma2/max
SetupIconFile={#Icon}
UninstallDisplayIcon={app}\bin\{#Program}.exe
WizardStyle=modern dynamic

[Files]
; An older version replaces a newer one as well.
Source: "{#Files}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs; AfterInstall: AddToList
Source: "{#CompilerPath}\license.txt"; DestDir: "{app}\{#Licenses}\inno-setup"; \
  Flags: ignoreversion; AfterInstall: AddToList

[Icons]
; Windows takes the name of the app from here, such as for its media controls.
Name: "{autoprograms}\{#App}"; Filename: "{app}\bin\{#Program}.exe"; AppUserModelID: "{#Id}"

[Run]
Filename: "{app}\bin\{#Program}.exe"; Description: "{cm:LaunchProgram,{#App}}"; \
  Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: files; Name: "{app}\{#List}"

[Code]
const
  WM_CLOSE = $0010;

var
  Before, Now: TStringList;
  Opened: Boolean;

function FindWindow(ClassName, Title: String): HWND;
external 'FindWindowW@user32.dll stdcall';
function IsWindowVisible(Window: HWND): Integer;
external 'IsWindowVisible@user32.dll stdcall';

{ Whether this program runs from where the app is installed. Windows lets nobody write to it then. }
function Runs(Name: String): Boolean;
begin
  Name := ExpandConstant('{app}\bin\') + Name;
  Result := False;
  if FileExists(Name) then
    try
      TFileStream.Create(Name, fmOpenReadWrite or fmShareDenyNone).Free;
    except
      Result := True;
    end;
end;

{ Whether the app runs, the program that GLib starts with it and that ends some seconds later, or the
  one that the app converts songs with. }
function AppRuns: Boolean;
begin
  Result := Runs('{#Program}.exe') or Runs('gdbus.exe') or Runs('ffmpeg.exe');
end;

{ The class is that of every window of GTK. A folder can have the same title. }
function FindAppWindow: HWND;
begin
  Result := FindWindow('gdkSurfaceToplevel', '{#App}');
end;

{ Close the app as its own close button does, so that it can ask about edits and finish what it
  does. Return whether it is closed. }
function CloseApp: Boolean;
var
  Window: HWND;
  Waited: Integer;
begin
  while AppRuns do
  begin
    Window := FindAppWindow;
    if Window <> 0 then
      PostMessage(Window, WM_CLOSE, 0, 0);
    Waited := 0;
    while AppRuns and (Waited < 10000) do
    begin
      Sleep(100);
      Waited := Waited + 100;
    end;
    if AppRuns and (SuppressibleMsgBox('{#App} is still open.' + #13#10#13#10
      + 'It does not close while it has edits to save, or while it saves or renames files. '
      + 'Finish that, close it, and then click Retry.',
      mbError, MB_RETRYCANCEL, IDCANCEL) = IDCANCEL) then
    begin
      Result := False;
      exit;
    end;
  end;
  Result := True;
end;

{ Return the reason if there is one to install nothing. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Installed: String;
begin
  Installed := WizardForm.PrevAppDir;
  if DirExists(Installed) and (CompareText(Installed, ExpandConstant('{app}')) <> 0) then
    Result := '{#App} is installed in ' + Installed + '. To move it, remove it there first. '
      + 'Nothing was changed.'
  else if not CloseApp then
    Result := '{#App} is still open. Nothing was changed.';
end;

procedure AddToList;
begin
  Now.Add(CurrentFilename);
end;

{ Delete the files of the version before that this one no longer has. Whatever else is in the folder
  is not from an installer. What cannot be deleted stays in the list for the next update.
  The names in the list start with this constant. If they do not, it is not from an installer. }
procedure DeleteOldFiles;
var
  I: Integer;
  Name: String;
begin
  for I := 0 to Before.Count - 1 do
    if (Pos('{app}\', Before[I]) = 1) and (Now.IndexOf(Before[I]) < 0) then
    begin
      Name := ExpandConstant(Before[I]);
      if not DeleteFile(Name) and FileExists(Name) then
        Now.Add(Before[I]);
      { This only deletes a folder that is empty. }
      RemoveDir(ExtractFileDir(Name));
    end;
end;

{ Open the app if /OPEN names it. The app updates itself like that: it starts its installer, ends, and
  is to come back. Windows only lets it come to the front while this installer is there, so this
  waits for its window. }
procedure OpenApp;
var
  App: String;
  Code, Waited: Integer;
begin
  App := ExpandConstant('{param:OPEN}');
  if (App = '') or Opened then
    exit;
  Opened := True;
  if not Exec(App, '', ExtractFileDir(App), SW_SHOWNORMAL, ewNoWait, Code) then
    exit;
  Waited := 0;
  while (IsWindowVisible(FindAppWindow) = 0) and (Waited < 10000) do
  begin
    Sleep(100);
    Waited := Waited + 100;
  end;
end;

procedure CurStepChanged(Step: TSetupStep);
var
  List: String;
begin
  List := ExpandConstant('{app}\{#List}');
  if Step = ssInstall then
  begin
    Before := TStringList.Create;
    Now := TStringList.Create;
    if FileExists(List) then
      Before.LoadFromFile(List);
  end
  else if Step = ssPostInstall then
  begin
    DeleteOldFiles;
    Now.SaveToFile(List);
    OpenApp;
  end;
end;

{ The app comes back whatever became of the update. }
procedure DeinitializeSetup;
begin
  OpenApp;
end;

{ Offer to delete the library and the settings. }
procedure AskAboutData(Folder: String);
var
  Lost: String;
begin
  Lost := 'Tags that are only in the library are lost then.';
  if FileExists(Folder + '\rename-pending.txt') then
    Lost := Lost + ' Renaming files was interrupted, and those that still have temporary names do '
      + 'not get their names back.';
  if (MsgBox('Your library, playlist and settings are still in this folder. {#App} finds them '
      + 'there if you install it again.' + #13#10#13#10 + Folder + #13#10#13#10
      + 'Do you want to delete the folder as well? ' + Lost
      + ' Files in other places, such as your music, stay as they are.',
      mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES)
    and not DelTree(Folder, True, True, True) then
    MsgBox('Not everything in the folder could be deleted. Maybe a program still uses it.',
      mbError, MB_OK);
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Data: String;
begin
  Data := ExpandConstant('{localappdata}\{#Program}');
  if (Step = usAppMutexCheck) and not CloseApp then
    Abort
  else if (Step = usPostUninstall) and not UninstallSilent and DirExists(Data) then
    AskAboutData(Data);
end;
