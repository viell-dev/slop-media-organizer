; The installer for Windows, made with Inno Setup by package_windows.py, which defines:
; - Files: the folder with everything to install
; - Icon: the icon of the app
; - Version: the version of the app
; - Number: the version without the part after its hyphen
; - the languages besides American English that somebody has signed off, such as sv

#define App "Media Organizer"
#define Program "media-organizer"
; Windows and later installers know the app by this, so it has to stay the same. src/windows.rs has
; it too.
#define Id "io.github.viell_dev.MediaOrganizer"
#define Licenses "share\doc\media-organizer\licenses"
; What the installer has put into the folder of the app. Later installers read it.
#define List "installed-files.txt"
#define Site "https://github.com/viell-dev/slop-media-organizer"
; What Explorer offers the app for under Open with: every song and video that it plays. A test
; compares them with the app. An image of a disc is not among them, as Windows opens it as a drive.
#define Types ".aac .aif .aifc .aiff .ape .asf .avi .bw64 .dff .dsf .flac .flv .m2ts .m4a .m4b .m4v " + \
  ".mka .mkv .mov .mp+ .mp2 .mp3 .mp4 .mpc .mpeg .mpg .mpp .mts .oga .ogg .ogv .opus .rf64 .spx " + \
  ".tak .ts .tta .vob .wav .webm .wma .wmv .wv "
; What such a file is called in the registry.
#define Media "MediaOrganizer.File"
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
; Explorer looks at the types of files again.
ChangesAssociations=yes
WizardStyle=modern dynamic
; Setup is in the language of Windows, or in English if it does not have that one. It asks nobody, and
; an update does not stay in a language that was only taken as there was no better one.
ShowLanguageDialog=no
UsePreviousLanguage=no

; A language is only here if somebody has signed it off, as nobody is asked before it is used.
; British English would not change a word on the pages that are shown, so it has none.
[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
#ifdef sv
Name: "sv"; MessagesFile: "compiler:Languages\Swedish.isl"
#endif

#ifdef sv
[Messages]
; This one has a grammar mistake in Swedish.isl.
sv.ReadyLabel2a=Klicka på Installera om du vill fortsätta, eller på Tillbaka om du vill granska eller ändra något.
#endif

[CustomMessages]
About=Play and organize your media library
StillOpen={#App} is still open.%n%nIt does not close while it has edits to save, or while it saves or renames files. Finish that, close it, and then click Retry.
Elsewhere={#App} is installed in %1. To move it, remove it there first. Nothing was changed.
NotClosed={#App} is still open. Nothing was changed.
DeleteData=Your library, playlist and settings are still in this folder. {#App} finds them there if you install it again.%n%n%1%n%nDo you want to delete the folder as well? Tags that are only in the library are lost then. Files in other places, such as your music, stay as they are.
Halfway=Renaming files was interrupted, and those that still have temporary names do not get their names back if you delete the folder.
NotDeleted=Not everything in the folder could be deleted. Maybe a program still uses it.
#ifdef sv
sv.About=Spela upp och organisera ditt mediebibliotek
sv.StillOpen={#App} är fortfarande öppet.%n%nDet stängs inte så länge det har ändringar som inte är sparade, eller medan det sparar eller byter namn på filer. Gör klart det, stäng programmet och klicka sedan på Försök igen.
sv.Elsewhere={#App} är installerat i %1. Avinstallera det där först om du vill flytta det. Ingenting har ändrats.
sv.NotClosed={#App} är fortfarande öppet. Ingenting har ändrats.
sv.DeleteData=Ditt bibliotek, din spellista och dina inställningar finns kvar i den här mappen. {#App} hittar dem där om du installerar det igen.%n%n%1%n%nVill du radera mappen också? Taggar som bara finns i biblioteket går då förlorade. Filer på andra ställen, till exempel din musik, lämnas som de är.
sv.Halfway=Ett namnbyte på filer avbröts. De filer som fortfarande har tillfälliga namn får inte tillbaka sina egna om du raderar mappen.
sv.NotDeleted=Det gick inte att radera allt i mappen. Ett program kanske fortfarande använder något i den.
#endif

[Files]
; An older version replaces a newer one as well.
Source: "{#Files}\*"; Excludes: "\bin\{#Program}.exe"; DestDir: "{app}"; \
  Flags: ignoreversion recursesubdirs; BeforeInstall: MoveAside; AfterInstall: AddToList
Source: "{#CompilerPath}\license.txt"; DestDir: "{app}\{#Licenses}\inno-setup"; \
  Flags: ignoreversion; AfterInstall: AddToList
; The last one, as nobody can start the app until then. See HoldApp.
Source: "{#Files}\bin\{#Program}.exe"; DestDir: "{app}\bin"; Flags: ignoreversion; \
  BeforeInstall: LetGoOfApp; AfterInstall: AddToList

[Icons]
; Windows takes the name of the app from here, such as for its media controls.
Name: "{autoprograms}\{#App}"; Filename: "{app}\bin\{#Program}.exe"; AppUserModelID: "{#Id}"

; Explorer offers the app for its types, and Windows lists it under Default apps. It becomes the default
; for none. A type has no name here, so Windows takes its own, such as FLAC File.
; For each of several files, Explorer starts the app once. Player lets it do so for up to 100 instead of
; 15. The app puts them together again, see src/ui/library/opening.rs.
[Registry]
Root: HKA; Subkey: "Software\Classes\{#Media}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#Media}\Application"; ValueType: string; \
  ValueName: "ApplicationName"; ValueData: "{#App}"
Root: HKA; Subkey: "Software\Classes\{#Media}\Application"; ValueType: string; \
  ValueName: "AppUserModelID"; ValueData: "{#Id}"
Root: HKA; Subkey: "Software\Classes\{#Media}\DefaultIcon"; ValueType: string; \
  ValueData: "{app}\bin\{#Program}.exe,0"
Root: HKA; Subkey: "Software\Classes\{#Media}\shell\open"; ValueType: string; \
  ValueName: "MultiSelectModel"; ValueData: "Player"
Root: HKA; Subkey: "Software\Classes\{#Media}\shell\open\command"; ValueType: string; \
  ValueData: """{app}\bin\{#Program}.exe"" ""%1"""
; If somebody chooses the program itself, such as for a type that is not in the list.
Root: HKA; Subkey: "Software\Classes\Applications\{#Program}.exe"; ValueType: string; \
  ValueName: "FriendlyAppName"; ValueData: "{#App}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\{#Program}.exe\shell\open"; \
  ValueType: string; ValueName: "MultiSelectModel"; ValueData: "Player"
Root: HKA; Subkey: "Software\Classes\Applications\{#Program}.exe\shell\open\command"; \
  ValueType: string; ValueData: """{app}\bin\{#Program}.exe"" ""%1"""
Root: HKA; Subkey: "Software\{#Program}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\{#Program}\Capabilities"; ValueType: string; \
  ValueName: "ApplicationName"; ValueData: "{#App}"
Root: HKA; Subkey: "Software\{#Program}\Capabilities"; ValueType: string; \
  ValueName: "ApplicationDescription"; ValueData: "{cm:About}"
Root: HKA; Subkey: "Software\RegisteredApplications"; ValueType: string; \
  ValueName: "{#App}"; ValueData: "Software\{#Program}\Capabilities"; Flags: uninsdeletevalue
#define Type ""
#define Rest Types
#sub AddType
  #expr Type = Copy(Rest, 1, Pos(" ", Rest) - 1)
  #expr Rest = Copy(Rest, Pos(" ", Rest) + 1)
Root: HKA; Subkey: "Software\{#Program}\Capabilities\FileAssociations"; ValueType: string; \
  ValueName: "{#Type}"; ValueData: "{#Media}"
Root: HKA; Subkey: "Software\Classes\Applications\{#Program}.exe\SupportedTypes"; \
  ValueType: string; ValueName: "{#Type}"
Root: HKA; Subkey: "Software\Classes\{#Type}"; Flags: uninsdeletekeyifempty
Root: HKA; Subkey: "Software\Classes\{#Type}\OpenWithProgids"; ValueType: string; \
  ValueName: "{#Media}"; Flags: uninsdeletevalue uninsdeletekeyifempty
#endsub
#for {0; Rest != ""; 0} AddType

[Run]
Filename: "{app}\bin\{#Program}.exe"; Description: "{cm:LaunchProgram,{#App}}"; \
  Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: files; Name: "{app}\{#List}"
; See MoveAside.
Type: files; Name: "{app}\bin\is-*.old"

[Code]
const
  WM_CLOSE = $0010;

var
  Before, Now, Moved: TStringList;
  Held: TFileStream;
  Opened: Boolean;

function FindWindow(ClassName, Title: String): HWND;
external 'FindWindowW@user32.dll stdcall';
function IsWindowVisible(Window: HWND): Integer;
external 'IsWindowVisible@user32.dll stdcall';

{ Whether a program runs from this file, or uses it as a library. Nobody can write to it then. }
function InUse(Name: String): Boolean;
begin
  Name := ExpandConstant(Name);
  Result := False;
  if FileExists(Name) then
    try
      TFileStream.Create(Name, fmOpenReadWrite or fmShareDenyNone).Free;
    except
      Result := True;
    end;
end;

{ Whether the app runs, or the program that it converts songs with. }
function AppRuns: Boolean;
begin
  Result := InUse('{app}\bin\{#Program}.exe') or InUse('{app}\bin\ffmpeg.exe');
end;

{ The class is that of every window of GTK. A folder can have the same title. }
function FindAppWindow: HWND;
begin
  Result := FindWindow('gdkSurfaceToplevel', '{#App}');
end;

{ Close the app as its own close button does, so that it can ask about edits and finish what it
  does. Somebody can open it again meanwhile, so each new window is told the same. While the app has
  none, it only starts or writes to its library, which needs nobody. Return whether it is closed. }
function CloseApp: Boolean;
var
  Window, Told: HWND;
  Waited: Integer;
begin
  while AppRuns do
  begin
    Window := 0;
    Told := 0;
    Waited := 0;
    while AppRuns and ((Waited < 10000) or ((Window = 0) and (Waited < 40000))) do
    begin
      Window := FindAppWindow;
      if (Window <> 0) and (Window <> Told) then
      begin
        PostMessage(Window, WM_CLOSE, 0, 0);
        Told := Window;
        Waited := 0;
      end;
      Sleep(100);
      Waited := Waited + 100;
    end;
    if AppRuns and (SuppressibleMsgBox(CustomMessage('StillOpen'), mbError, MB_RETRYCANCEL,
      IDCANCEL) = IDCANCEL) then
    begin
      Result := False;
      exit;
    end;
  end;
  Result := True;
end;

{ Keep the program of the app open for nobody else, so that Windows refuses to start it. An app that
  starts while its files are replaced would lock some of them, and mix old and new ones. }
procedure HoldApp;
var
  Name: String;
begin
  Name := ExpandConstant('{app}\bin\{#Program}.exe');
  if FileExists(Name) then
    try
      Held := TFileStream.Create(Name, fmOpenRead or fmShareExclusive);
    except
      { Something else reads it. The update can do without this. }
    end;
end;

procedure LetGoOfApp;
begin
  if Held <> nil then
    Held.Free;
  Held := nil;
end;

{ GLib starts gdbus.exe with the app, and it ends three seconds after the last program that uses it.
  That can be any other one with GLib, so this does not wait until it has ended. }
procedure WaitForBus;
var
  Waited: Integer;
begin
  Waited := 0;
  while InUse('{app}\bin\gdbus.exe') and (Waited < 5000) do
  begin
    Sleep(100);
    Waited := Waited + 100;
  end;
end;

{ Return the reason if there is one to install nothing. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Installed: String;
begin
  Installed := WizardForm.PrevAppDir;
  if DirExists(Installed) and (CompareText(Installed, ExpandConstant('{app}')) <> 0) then
    Result := FmtMessage(CustomMessage('Elsewhere'), [Installed])
  else if not CloseApp then
    Result := CustomMessage('NotClosed')
  else
  begin
    HoldApp;
    WaitForBus;
  end;
end;

procedure AddToList;
begin
  Now.Add(CurrentFilename);
end;

{ Rename a file that another program still uses, see WaitForBus. Windows allows that, but not to
  replace it. The next update deletes the renamed one, as it is only in the list of this one. }
procedure MoveAside;
var
  Name, Aside: String;
begin
  if not InUse(CurrentFilename) then
    exit;
  Name := ExpandConstant(CurrentFilename);
  Aside := GenerateUniqueName(ExtractFileDir(Name), '.old');
  if RenameFile(Name, Aside) then
  begin
    Now.Add(ExtractFilePath(CurrentFilename) + ExtractFileName(Aside));
    Moved.Add(Name);
    Moved.Add(Aside);
  end;
end;

{ Give the renamed files their names back if this could not replace every file. Setup deletes the new
  ones then, as it found none with their names, and the app does not start without them. }
procedure MoveBack;
var
  I: Integer;
begin
  if Moved <> nil then
    for I := 0 to Moved.Count div 2 - 1 do
      if not FileExists(Moved[2 * I]) then
        RenameFile(Moved[2 * I + 1], Moved[2 * I]);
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
  { Setup still has it if it could not replace every file. }
  LetGoOfApp;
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
    Moved := TStringList.Create;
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
  MoveBack;
  OpenApp;
end;

{ Offer to delete the library and the settings. }
procedure AskAboutData(Folder: String);
var
  Question: String;
begin
  Question := FmtMessage(CustomMessage('DeleteData'), [Folder]);
  if FileExists(Folder + '\rename-pending.txt') then
    Question := Question + #13#10#13#10 + CustomMessage('Halfway');
  if (MsgBox(Question, mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES)
    and not DelTree(Folder, True, True, True) then
    MsgBox(CustomMessage('NotDeleted'), mbError, MB_OK);
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Data: String;
begin
  Data := ExpandConstant('{localappdata}\{#Program}');
  if Step = usAppMutexCheck then
  begin
    if not CloseApp then
      Abort;
    WaitForBus;
  end
  else if (Step = usPostUninstall) and not UninstallSilent and DirExists(Data) then
    AskAboutData(Data);
end;
