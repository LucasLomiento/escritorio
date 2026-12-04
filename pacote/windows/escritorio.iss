; Instalador do Escritório para Windows (Inno Setup 6). Gere com pacote\windows\gerar.ps1, que compila o programa e
; chama o ISCC com:
;   /DVersao=0.1.2 /DVersaoNumerica=0.1.2.0 /DExe=<escritorio-rs.exe> /DRaiz=<raiz do repositório> /O<pasta de saída>
;
; Instala só para o usuário (sem administrador) em %LOCALAPPDATA%\Programs\Escritorio: o programa (um executável só:
; fontes, ícones e imagens vão embutidos nele), as licenças e, se a pessoa quiser, os plugins do Claude Code. Não
; escreve nada no ~\.claude: os plugins só são copiados, e a última página diz como instalá-los com o próprio claude.

#ifndef Raiz
  #define Raiz AddBackslash(SourcePath) + "..\.."
#endif
#ifndef Versao
  #error Falta a versão: gere o instalador com pacote\windows\gerar.ps1 (ou passe /DVersao=x.y.z ao ISCC)
#endif
#ifndef VersaoNumerica
  #define VersaoNumerica Versao + ".0"
#endif
#ifndef Exe
  #define Exe Raiz + "\target\x86_64-pc-windows-msvc\release\escritorio-rs.exe"
#endif
; o mesmo AppUserModelID que o programa usa nas notificações: sem ele no atalho do menu Iniciar, o Windows não as mostra
#define Aumid "Escritorio.EscritorioRs"

[Setup]
AppId={{312C80B5-9AD2-4672-9842-4186B884875B}
AppName=Escritório
AppVersion={#Versao}
AppVerName=Escritório {#Versao}
AppPublisher=Escritório
AppPublisherURL=https://github.com/LucasLomiento/escritorio
AppComments=Os agentes do Claude Code num escritório em pixel art, com IDE e terminal
VersionInfoVersion={#VersaoNumerica}
VersionInfoProductName=Escritório
VersionInfoDescription=Instalador do Escritório
DefaultDirName={localappdata}\Programs\Escritorio
DefaultGroupName=Escritório
DisableProgramGroupPage=yes
DisableDirPage=auto
DisableReadyPage=no
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputBaseFilename=Escritorio-{#Versao}-setup
SetupIconFile={#Raiz}\crates\app\assets\brand\escritorio.ico
UninstallDisplayIcon={app}\escritorio-rs.exe
UninstallDisplayName=Escritório
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
; o programa aberto prende o .exe: o instalador pede para fechá-lo (as sessões continuam, o guardião roda de uma cópia)
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[CustomMessages]
ptbr.GrupoAoEntrar=Ao entrar no Windows:
ptbr.TarefaAbrirComWindows=Abrir o Escritório com o Windows
ptbr.GrupoPlugins=Opcionais:
ptbr.TarefaPlugins=Copiar os plugins do Claude Code (o uso do plano nos cartões e a caixa "Mandar mensagem"; você os instala depois, com o claude)
ptbr.DescricaoAtalho=Os agentes do Claude Code num escritório em pixel art, com IDE e terminal

[Tasks]
Name: "areadetrabalho"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "abrircomwindows"; Description: "{cm:TarefaAbrirComWindows}"; GroupDescription: "{cm:GrupoAoEntrar}"; Flags: unchecked
Name: "plugins"; Description: "{cm:TarefaPlugins}"; GroupDescription: "{cm:GrupoPlugins}"; Flags: unchecked

[InstallDelete]
; os plugins vão sempre numa cópia nova (sem arquivos de uma versão anterior)
Type: filesandordirs; Name: "{app}\plugins"
; desmarcado ao atualizar: tira o atalho que uma instalação anterior pôs
Type: files; Name: "{autodesktop}\Escritório.lnk"; Tasks: not areadetrabalho

[UninstallDelete]
; o COMO-INSTALAR.txt é escrito pelo [Code], fora da lista de arquivos do desinstalador
Type: filesandordirs; Name: "{app}\plugins"

[Files]
Source: "{#Exe}"; DestDir: "{app}"; DestName: "escritorio-rs.exe"; Flags: ignoreversion
Source: "{#Raiz}\LICENSE"; DestDir: "{app}\licencas"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "{#Raiz}\NOTICE.md"; DestDir: "{app}\licencas"; Flags: ignoreversion
Source: "{#Raiz}\crates\app\assets\fonts\LICENSE-*"; DestDir: "{app}\licencas"; Flags: ignoreversion
Source: "{#Raiz}\crates\app\assets\icones-arquivos\LICENSE"; DestDir: "{app}\licencas"; DestName: "LICENSE-MaterialIconTheme"; Flags: ignoreversion
Source: "{#Raiz}\plugins\*"; DestDir: "{app}\plugins"; Excludes: ".gitignore,node_modules,types,tsconfig.json"; Flags: ignoreversion recursesubdirs createallsubdirs; Tasks: plugins

[Icons]
Name: "{autoprograms}\Escritório"; Filename: "{app}\escritorio-rs.exe"; WorkingDir: "{%USERPROFILE}"; Comment: "{cm:DescricaoAtalho}"; AppUserModelID: "{#Aumid}"
Name: "{autodesktop}\Escritório"; Filename: "{app}\escritorio-rs.exe"; WorkingDir: "{%USERPROFILE}"; Comment: "{cm:DescricaoAtalho}"; AppUserModelID: "{#Aumid}"; Tasks: areadetrabalho

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Escritorio"; ValueData: """{app}\escritorio-rs.exe"""; Flags: uninsdeletevalue; Tasks: abrircomwindows
; desmarcada ao atualizar: tira o que uma instalação anterior pôs
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Escritorio"; Flags: deletevalue; Tasks: not abrircomwindows
; o clique numa notificação abre escritorio-rs://agente/<id>, que abre o app mesmo fechado (o app também registra isto
; ao abrir; o mesmo comando, "<exe>" "%1"); o AppUserModelID das notificações (o app grava o ícone ao abrir). Os dois
; saem na desinstalação
Root: HKCU; Subkey: "Software\Classes\escritorio-rs"; ValueType: string; ValueName: ""; ValueData: "URL:Escritório"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\escritorio-rs"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\escritorio-rs\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\escritorio-rs.exe"",0"
Root: HKCU; Subkey: "Software\Classes\escritorio-rs\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\escritorio-rs.exe"" ""%1"""
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\{#Aumid}"; ValueType: string; ValueName: "DisplayName"; ValueData: "Escritório"; Flags: uninsdeletekey

[Run]
Filename: "{app}\escritorio-rs.exe"; WorkingDir: "{%USERPROFILE}"; Description: "{cm:LaunchProgram,Escritório}"; Flags: nowait postinstall skipifsilent; Check: not Reabrir
; a atualização pelo próprio app (Configurações > Atualizações) roda calada com /REABRIR=1: o app fechou para
; instalar e abre de novo no fim, mesmo sem janelas
Filename: "{app}\escritorio-rs.exe"; WorkingDir: "{%USERPROFILE}"; Flags: nowait; Check: Reabrir

[Code]
var
  PaginaPlugins: TOutputMsgMemoWizardPage;

{ /REABRIR=1: aberto pelo app para atualizar; abre o app de novo no fim }
function Reabrir(): Boolean;
begin
  Result := ExpandConstant('{param:REABRIR|0}') = '1';
end;

function ComoInstalarPlugins(): String;
var
  Pasta: String;
begin
  Pasta := ExpandConstant('{app}\plugins');
  Result :=
    'Os plugins foram copiados para ' + Pasta + '.' + #13#10 +
    'O instalador não mexe na pasta do Claude Code (~\.claude): para usá-los, rode no PowerShell:' + #13#10 + #13#10 +
    '  claude plugin marketplace add "' + Pasta + '"' + #13#10 +
    '  claude plugin install escritorio@escritorio-rs' + #13#10 +
    '  claude plugin install escritorio-mensagens@escritorio-rs' + #13#10 + #13#10 +
    'Com mais de uma conta do Claude Code, repita depois de $env:CLAUDE_CONFIG_DIR = "$HOME\.claude-outra".' + #13#10 + #13#10 +
    'Para tirá-los (antes de desinstalar o Escritório):' + #13#10 + #13#10 +
    '  claude plugin uninstall escritorio@escritorio-rs' + #13#10 +
    '  claude plugin uninstall escritorio-mensagens@escritorio-rs' + #13#10 +
    '  claude plugin marketplace remove escritorio-rs' + #13#10 + #13#10 +
    'Este texto fica também em ' + Pasta + '\COMO-INSTALAR.txt.';
end;

procedure InitializeWizard();
begin
  PaginaPlugins := CreateOutputMsgMemoPage(wpInstalling, 'Plugins do Claude Code',
    'Opcionais: o Escritório funciona sem eles.',
    'Os plugins falam só com o Escritório desta máquina (127.0.0.1) e precisam do Claude Code 2.1.287 ou mais novo.',
    '');
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := (PaginaPlugins <> nil) and (PageID = PaginaPlugins.ID) and not WizardIsTaskSelected('plugins');
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('plugins') then
  begin
    PaginaPlugins.RichEditViewer.Lines.Text := ComoInstalarPlugins();
    SaveStringToFile(ExpandConstant('{app}\plugins\COMO-INSTALAR.txt'), ComoInstalarPlugins(), False);
  end;
end;

{ --- desinstalar ------------------------------------------------------------------------------------------------- }

{ O Escritório instalado está aberto? (pelo caminho do executável, via WMI; sem WMI, segue como se não estivesse) }
function ProgramaAberto(): Boolean;
var
  Wmi, Servico, Lista: Variant;
  Exe: String;
begin
  Result := False;
  Exe := ExpandConstant('{app}\escritorio-rs.exe');
  StringChangeEx(Exe, '\', '\\', True);
  StringChangeEx(Exe, '''', '\''', True);
  try
    Wmi := CreateOleObject('WbemScripting.SWbemLocator');
    Servico := Wmi.ConnectServer('.', 'root\CIMV2');
    Lista := Servico.ExecQuery('SELECT ProcessId FROM Win32_Process WHERE ExecutablePath = ''' + Exe + '''');
    Result := Lista.Count > 0;
  except
    Result := False;
  end;
end;

function InitializeUninstall(): Boolean;
begin
  Result := True;
  while Result and ProgramaAberto() do
    Result := SuppressibleMsgBox('O Escritório está aberto. Feche-o (as sessões do Claude Code continuam) e clique em Repetir.',
      mbError, MB_RETRYCANCEL, IDCANCEL) = IDRETRY;
end;

{ A pasta de dados do app: $XDG_DATA_HOME\escritorio-rs, ou %USERPROFILE%\.local\share\escritorio-rs }
function PastaDeDados(): String;
var
  Base: String;
begin
  Base := GetEnv('XDG_DATA_HOME');
  if (Length(Base) < 3) or (Copy(Base, 2, 2) <> ':\') then
    Base := ExpandConstant('{%USERPROFILE}\.local\share');
  Result := AddBackslash(Base) + 'escritorio-rs';
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Dados: String;
begin
  { sem poder perguntar (desinstalação silenciosa), os dados ficam }
  if (CurUninstallStep <> usPostUninstall) or UninstallSilent() then
    exit;
  Dados := PastaDeDados();
  if not DirExists(Dados) then
    exit;
  if SuppressibleMsgBox('Apagar também os seus dados do Escritório?' + #13#10 + #13#10 + Dados + #13#10 + #13#10 +
      'Ali ficam as configurações, os personagens, as tarefas e o histórico do app (as conversas do Claude Code, no ' +
      '~\.claude, não são tocadas). Se não apagar, eles voltam quando você instalar o Escritório de novo.',
      mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
  begin
    if not DelTree(Dados, True, True, True) then
      SuppressibleMsgBox('Não consegui apagar tudo em ' + Dados + '.', mbError, MB_OK, IDOK);
  end;
end;
