; Instalador do Office para Windows (Inno Setup 6). Gere com pacote\windows\gerar.ps1, que compila o programa e
; chama o ISCC com:
;   /DVersao=0.1.2 /DVersaoNumerica=0.1.2.0 /DExe=<escritorio-rs.exe> /DExeIas=<escritorio-ias.exe> /DRaiz=<raiz do repositório>
;   /O<pasta de saída>
;
; Instala só para o usuário (sem administrador) em %LOCALAPPDATA%\Programs\Escritorio: o programa (um executável só:
; fontes, ícones e imagens vão embutidos nele), o servidor das outras IAs (escritorio-ias.exe, que o app passa ao
; Claude Code quando o ChatGPT ou o Gemini estão ligados nas Configurações; roda de uma cópia na pasta de dados, então
; não prende a atualização), as licenças e, se a pessoa quiser, os plugins do Claude Code. Não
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
#ifndef ExeIas
  #define ExeIas ExtractFilePath(Exe) + "escritorio-ias.exe"
#endif
; o mesmo AppUserModelID que o programa usa nas notificações: sem ele no atalho do menu Iniciar, o Windows não as mostra
#define Aumid "Escritorio.EscritorioRs"

[Setup]
AppId={{312C80B5-9AD2-4672-9842-4186B884875B}
AppName=Office
AppVersion={#Versao}
AppVerName=Office {#Versao}
AppPublisher=Office
AppPublisherURL=https://github.com/LucasLomiento/escritorio
AppComments={cm:DescricaoAtalho}
VersionInfoVersion={#VersaoNumerica}
VersionInfoProductName=Office
VersionInfoDescription=Instalador do Office
; a pasta, o AppId, o nome do instalador (a atualização pelo app procura Escritorio-<versão>-setup.exe), o
; AppUserModelID e o valor do Run ficam com o nome antigo de propósito: são a identidade de quem já instalou
DefaultDirName={localappdata}\Programs\Escritorio
DefaultGroupName=Office
DisableProgramGroupPage=yes
DisableDirPage=auto
DisableReadyPage=no
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputBaseFilename=Escritorio-{#Versao}-setup
SetupIconFile={#Raiz}\crates\app\assets\brand\escritorio.ico
UninstallDisplayIcon={app}\office.ico
; no fim avisa o Explorer para reler os ícones (o cache dos ícones guardados pelo caminho do exe)
ChangesAssociations=yes
UninstallDisplayName=Office
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
; o programa aberto prende o .exe: o instalador pede para fechá-lo (as sessões continuam, o guardião roda de uma cópia)
CloseApplications=yes
RestartApplications=no
; o idioma segue o da interface do Windows, sem perguntar: português num Windows em português (pt-BR ou pt-PT), inglês
; (o primeiro da lista) em qualquer outro
LanguageDetectionMethod=uilanguage
ShowLanguageDialog=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[CustomMessages]
ptbr.GrupoAoEntrar=Ao entrar no Windows:
ptbr.TarefaAbrirComWindows=Abrir o Office com o Windows
ptbr.GrupoPlugins=Opcionais:
ptbr.TarefaPlugins=Copiar os plugins do Claude Code (o uso do plano nos cartões e a caixa "Mandar mensagem"; você os instala depois, com o claude)
ptbr.DescricaoAtalho=Os agentes do Claude Code num escritório em pixel art, com IDE e terminal
ptbr.PluginsCopiados=Os plugins foram copiados para %1.
ptbr.PluginsNaoMexe=O instalador não mexe na pasta do Claude Code (~\.claude): para usá-los, rode no PowerShell:
ptbr.PluginsOutraConta=Com mais de uma conta do Claude Code, repita depois de $env:CLAUDE_CONFIG_DIR = "$HOME\.claude-outra".
ptbr.PluginsTirar=Para tirá-los (antes de desinstalar o Office):
ptbr.PluginsTextoEm=Este texto fica também em %1.
ptbr.PaginaPluginsTitulo=Plugins do Claude Code
ptbr.PaginaPluginsSubtitulo=Opcionais: o Office funciona sem eles.
ptbr.PaginaPluginsTexto=Os plugins falam só com o Office desta máquina (127.0.0.1) e precisam do Claude Code 2.1.287 ou mais novo.
ptbr.ProgramaAberto=O Office está aberto. Feche-o (as sessões do Claude Code continuam) e clique em Repetir.
ptbr.ApagarDados=Apagar também os seus dados do Office?
ptbr.ApagarDadosExplica=Ali ficam as configurações, os personagens, as tarefas e o histórico do app (as conversas do Claude Code, no ~\.claude, não são tocadas). Se não apagar, eles voltam quando você instalar o Office de novo.
ptbr.NaoApagou=Não consegui apagar tudo em %1.
en.GrupoAoEntrar=When Windows starts:
en.TarefaAbrirComWindows=Open Office when Windows starts
en.GrupoPlugins=Optional:
en.TarefaPlugins=Copy the Claude Code plugins (plan usage on the cards and the "Send message" box; you install them later, with claude)
en.DescricaoAtalho=Your Claude Code agents in a pixel art office, with an IDE and a terminal
en.PluginsCopiados=The plugins were copied to %1.
en.PluginsNaoMexe=The installer doesn't touch the Claude Code folder (~\.claude). To use them, run in PowerShell:
en.PluginsOutraConta=With more than one Claude Code account, repeat after $env:CLAUDE_CONFIG_DIR = "$HOME\.claude-other".
en.PluginsTirar=To remove them (before uninstalling Office):
en.PluginsTextoEm=This text is also in %1.
en.PaginaPluginsTitulo=Claude Code plugins
en.PaginaPluginsSubtitulo=Optional: Office works without them.
en.PaginaPluginsTexto=The plugins only talk to Office on this computer (127.0.0.1) and need Claude Code 2.1.287 or newer.
en.ProgramaAberto=Office is open. Close it (your Claude Code sessions keep running) and click Retry.
en.ApagarDados=Also delete your Office data?
en.ApagarDadosExplica=This holds the app's settings, characters, tasks and history (your Claude Code conversations, in ~\.claude, are not touched). If you keep it, it comes back when you install Office again.
en.NaoApagou=Couldn't delete everything in %1.

[Tasks]
Name: "areadetrabalho"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "abrircomwindows"; Description: "{cm:TarefaAbrirComWindows}"; GroupDescription: "{cm:GrupoAoEntrar}"; Flags: unchecked
Name: "plugins"; Description: "{cm:TarefaPlugins}"; GroupDescription: "{cm:GrupoPlugins}"; Flags: unchecked

[InstallDelete]
; os plugins vão sempre numa cópia nova (sem arquivos de uma versão anterior)
Type: filesandordirs; Name: "{app}\plugins"
; desmarcado ao atualizar: tira o atalho que uma instalação anterior pôs
Type: files; Name: "{autodesktop}\Office.lnk"; Tasks: not areadetrabalho
; os atalhos dos nomes de antes (o app se chamava Escritório, Bullpen e Crew): os novos têm outro nome. O do
; Bullpen tem o mesmo AppUserModelID do Office, e com ele no menu Iniciar a barra de tarefas mostrava o ícone dele
Type: files; Name: "{autodesktop}\Crew.lnk"
Type: files; Name: "{autoprograms}\Crew.lnk"
Type: files; Name: "{autodesktop}\Bullpen.lnk"
Type: files; Name: "{autoprograms}\Bullpen.lnk"
Type: files; Name: "{app}\bullpen.ico"
Type: files; Name: "{autodesktop}\Escritório.lnk"
Type: files; Name: "{autoprograms}\Escritório.lnk"

[UninstallDelete]
; o COMO-INSTALAR.txt é escrito pelo [Code], fora da lista de arquivos do desinstalador
Type: filesandordirs; Name: "{app}\plugins"

[Files]
Source: "{#Exe}"; DestDir: "{app}"; DestName: "escritorio-rs.exe"; Flags: ignoreversion
Source: "{#ExeIas}"; DestDir: "{app}"; DestName: "escritorio-ias.exe"; Flags: ignoreversion
; o ícone dos atalhos num arquivo de nome novo: o Windows guarda o ícone pelo caminho, e o do exe (o mesmo caminho de
; antes do Office) ficava com o logo antigo no cache da barra de tarefas e do menu Iniciar
Source: "{#Raiz}\crates\app\assets\brand\escritorio.ico"; DestDir: "{app}"; DestName: "office.ico"; Flags: ignoreversion
Source: "{#Raiz}\LICENSE"; DestDir: "{app}\licencas"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "{#Raiz}\NOTICE.md"; DestDir: "{app}\licencas"; Flags: ignoreversion
Source: "{#Raiz}\crates\app\assets\fonts\LICENSE-*"; DestDir: "{app}\licencas"; Flags: ignoreversion
Source: "{#Raiz}\crates\app\assets\icones-arquivos\LICENSE"; DestDir: "{app}\licencas"; DestName: "LICENSE-MaterialIconTheme"; Flags: ignoreversion
Source: "{#Raiz}\plugins\*"; DestDir: "{app}\plugins"; Excludes: ".gitignore,node_modules,types,tsconfig.json"; Flags: ignoreversion recursesubdirs createallsubdirs; Tasks: plugins

[Icons]
Name: "{autoprograms}\Office"; Filename: "{app}\escritorio-rs.exe"; WorkingDir: "{%USERPROFILE}"; IconFilename: "{app}\office.ico"; Comment: "{cm:DescricaoAtalho}"; AppUserModelID: "{#Aumid}"
Name: "{autodesktop}\Office"; Filename: "{app}\escritorio-rs.exe"; WorkingDir: "{%USERPROFILE}"; IconFilename: "{app}\office.ico"; Comment: "{cm:DescricaoAtalho}"; AppUserModelID: "{#Aumid}"; Tasks: areadetrabalho

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Escritorio"; ValueData: """{app}\escritorio-rs.exe"""; Flags: uninsdeletevalue; Tasks: abrircomwindows
; desmarcada ao atualizar: tira o que uma instalação anterior pôs
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Escritorio"; Flags: deletevalue; Tasks: not abrircomwindows
; o clique numa notificação abre escritorio-rs://agente/<id>, que abre o app mesmo fechado (o app também registra isto
; ao abrir; o mesmo comando, "<exe>" "%1"); o AppUserModelID das notificações (o app grava o ícone ao abrir). Os dois
; saem na desinstalação
Root: HKCU; Subkey: "Software\Classes\escritorio-rs"; ValueType: string; ValueName: ""; ValueData: "URL:Office"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\escritorio-rs"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\escritorio-rs\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\escritorio-rs.exe"",0"
Root: HKCU; Subkey: "Software\Classes\escritorio-rs\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\escritorio-rs.exe"" ""%1"""
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\{#Aumid}"; ValueType: string; ValueName: "DisplayName"; ValueData: "Office"; Flags: uninsdeletekey

[Run]
Filename: "{app}\escritorio-rs.exe"; WorkingDir: "{%USERPROFILE}"; Description: "{cm:LaunchProgram,Office}"; Flags: nowait postinstall skipifsilent; Check: not Reabrir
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
    FmtMessage(CustomMessage('PluginsCopiados'), [Pasta]) + #13#10 +
    CustomMessage('PluginsNaoMexe') + #13#10 + #13#10 +
    '  claude plugin marketplace add "' + Pasta + '"' + #13#10 +
    '  claude plugin install escritorio@escritorio-rs' + #13#10 +
    '  claude plugin install escritorio-mensagens@escritorio-rs' + #13#10 + #13#10 +
    CustomMessage('PluginsOutraConta') + #13#10 + #13#10 +
    CustomMessage('PluginsTirar') + #13#10 + #13#10 +
    '  claude plugin uninstall escritorio@escritorio-rs' + #13#10 +
    '  claude plugin uninstall escritorio-mensagens@escritorio-rs' + #13#10 +
    '  claude plugin marketplace remove escritorio-rs' + #13#10 + #13#10 +
    FmtMessage(CustomMessage('PluginsTextoEm'), [Pasta + '\COMO-INSTALAR.txt']);
end;

procedure InitializeWizard();
begin
  PaginaPlugins := CreateOutputMsgMemoPage(wpInstalling, CustomMessage('PaginaPluginsTitulo'),
    CustomMessage('PaginaPluginsSubtitulo'), CustomMessage('PaginaPluginsTexto'), '');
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

{ O Office instalado está aberto? (pelo caminho do executável, via WMI; sem WMI, segue como se não estivesse) }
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
    Result := SuppressibleMsgBox(CustomMessage('ProgramaAberto'), mbError, MB_RETRYCANCEL, IDCANCEL) = IDRETRY;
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
  if SuppressibleMsgBox(CustomMessage('ApagarDados') + #13#10 + #13#10 + Dados + #13#10 + #13#10 +
      CustomMessage('ApagarDadosExplica'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
  begin
    if not DelTree(Dados, True, True, True) then
      SuppressibleMsgBox(FmtMessage(CustomMessage('NaoApagou'), [Dados]), mbError, MB_OK, IDOK);
  end;
end;
