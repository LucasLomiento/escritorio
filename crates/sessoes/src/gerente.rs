//! O gerente das sessões vivas (port de `pty/manager.ts`): abre o Claude Code num terminal de verdade ou na conversa
//! nativa, o terminal comum (o shell, sem o Claude), lista, reencontra os guardiões que ficaram rodando, manda entrada,
//! redimensiona e fecha; retoma, copia (fork) e continua conversas; encerra e assume sessões abertas noutro terminal (só
//! processos que o registro de sessões do Claude Code confirma como aquela sessão, com início e executável batendo:
//! [`crate::procinfo`]).
//!
//! Sem servidor HTTP: a interface chama direto. As chamadas que abrem processo esperam o guardião subir (normalmente
//! dezenas de ms; no máximo 20 s): chame fora da thread da interface.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::thread;
use std::time::{Duration, Instant};

use nucleo::tipos::{AgentInfo, AgentKind, Ms, NativoEstado, NativoNaFila, PermissionRequestInfo, PtyInfo};
use serde_json::Value;

use crate::comum::{self, MODO_TUBO, Spec};
use crate::conexao;
use crate::eventos::{Evento, Eventos};
use crate::js::{self, len16};
use crate::memoria::{AjustesDaConversa, Memoria, modelo_valido, modo_valido};
use crate::nativo::edicoes::{self, Edicao};
use crate::nativo::perguntas::Pergunta;
use crate::nativo::protocolo::{Imagem, VAR_NATIVO, args_nativos};
use crate::nativo::sessao::SessaoNativa;
use crate::permissoes::{Decisao, Registro, ResultadoDecisao};
use crate::procinfo::{self, ProcInfo, RegisteredProc};
use crate::processo::{Abridor, DoProcesso, Erro, Processo};
use crate::tela::Tela;
use crate::ultima::{conversa_gravada, e_id_de_sessao, modo_gravado, ultima_conversa};

// as sessões de outras IAs (o programa interativo da IA no lugar do Claude Code, num terminal daqui)
pub mod outras_ias;
pub use outras_ias::{ProgramaDeOutraIa, ProgramaDeOutraIaFn};

/// Terminais encerrados continuam na lista por um tempo, para a tela final ainda poder ser vista.
const EXITED_KEEP_MS: Ms = 10 * 60_000;
pub const MAX_PTYS: usize = 12;
/// Quanto esperar o processo de fora sair antes de retomar a sessão aqui (depois, encerra à força).
const TAKEOVER_WAIT: Duration = Duration::from_secs(5);
/// Depois de encerrar à força: quanto mais esperar.
const FORCE_WAIT: Duration = Duration::from_secs(3);
/// Entrada mais longa de uma vez no terminal.
const ENTRADA_MAX: usize = 64 * 1024;

/// Variáveis que o Claude Code põe no ambiente das próprias ferramentas. Se o app foi aberto de dentro de uma sessão, o
/// Claude aberto aqui se acharia uma sessão-filha (e desligaria o transcript).
pub(crate) const INHERITED_SESSION_VARS: [&str; 12] = [
    "CLAUDECODE",
    "AI_AGENT",
    "CLAUDE_PID",
    "CLAUDE_EFFORT",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_SSE_PORT",
];

/// Uma conta do Claude Code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conta {
    pub id: String,
    /// Pasta de configuração da conta (vira CLAUDE_CONFIG_DIR, exceto a padrão).
    pub dir: PathBuf,
    pub padrao: bool,
}

/// O que o gerente precisa saber de um agente para retomá-lo, copiá-lo, encerrá-lo ou assumi-lo (o `PtyAgentRef`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgenteRef {
    pub id: String,
    /// Agente principal (não subagente).
    pub principal: bool,
    pub conta: String,
    pub session_id: String,
    pub cwd: Option<String>,
    /// Subagente: o agente que o criou.
    pub pai: Option<String>,
}

/// Como abrir uma sessão: nativa (conversa desenhada pelo Escritório) ou o Claude Code de verdade num terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModoSessao {
    Nativo,
    Terminal,
}

/// Tamanho e modo de uma sessão (`None` = o padrão: 100×30, modo do [`Config::nativo`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Abrir {
    pub cols: Option<u16>,
    pub rows: Option<u16>,
    pub modo: Option<ModoSessao>,
}

/// Pedido de uma sessão nova (Novo agente).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NovaSessao {
    /// Pasta do projeto (caminho absoluto).
    pub cwd: String,
    /// Conta (`None` = a padrão).
    pub conta: Option<String>,
    pub cols: Option<u16>,
    pub rows: Option<u16>,
    /// Primeira mensagem (no terminal, vai depois de `--`; na nativa, como mensagem).
    pub prompt: Option<String>,
    /// Nome da sessão (`claude -n`).
    pub nome: Option<String>,
    pub modo: Option<ModoSessao>,
    /// Remote Control do Claude Code (`--remote-control`, ver [`Config::controle_remoto`]): `None` = o padrão da
    /// configuração.
    pub controle_remoto: Option<bool>,
}

type Fn0<T> = Arc<dyn Fn() -> T + Send + Sync>;
/// Acha um agente do Escritório pelo id.
pub type BuscaAgente = Arc<dyn Fn(&str) -> Option<AgenteRef> + Send + Sync>;

/// Uma conversa nova saiu de outra (bifurcada, voltada a uma mensagem, ou aberta no lugar de uma que não tinha
/// mensagens): o terminal dela, que acabou de abrir, e a sessão de origem. O Escritório a mostra no projeto da origem, que
/// pode não ser o da pasta. Chamado na thread de quem abriu.
pub type AoDerivar = Arc<dyn Fn(&PtyInfo, &str) + Send + Sync>;

/// Os argumentos a mais do `claude` de uma sessão, pela pasta dela.
pub type ArgsClaude = Arc<dyn Fn(&str) -> Vec<String> + Send + Sync>;

/// O nome de uma sessão no Remote Control, pela pasta e pelo agente (retomar, bifurcar, assumir; `None` numa sessão nova).
pub type NomeRemoto = Arc<dyn Fn(&str, Option<&str>) -> Option<String> + Send + Sync>;

/// O começo dos nomes que o Claude Code inventa no Remote Control, pela pasta da sessão (ver [`Config::prefixo_remoto`]).
pub type PrefixoRemoto = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// A variável do Claude Code com o começo dos nomes que ele inventa no Remote Control (`--remote-control-session-name-
/// prefix`; o padrão é o nome do computador).
pub const VAR_PREFIXO_REMOTO: &str = "CLAUDE_REMOTE_CONTROL_SESSION_NAME_PREFIX";

/// O shell escolhido (programa e argumentos), ou `None` para o automático.
pub type EscolhaDeShell = Arc<dyn Fn() -> Option<(PathBuf, Vec<String>)> + Send + Sync>;

/// Configuração das sessões.
#[derive(Clone)]
pub struct Config {
    /// Pasta dos sockets e registros dos guardiões (ver [`comum::pasta_dos_guardioes`]).
    pub pasta: PathBuf,
    pub claude_bin: PathBuf,
    /// Procura o Claude Code de novo quando o `claude_bin` deixou de rodar (foi reinstalado em outro lugar, como do
    /// instalador próprio para o npm): a sessão abre com o novo, sem reiniciar o app.
    pub achar_claude: Option<Fn0<PathBuf>>,
    pub contas: Fn0<Vec<Conta>>,
    /// Comando do guardião (o programa e os argumentos antes de `rodar`). Padrão: o próprio executável + `guardiao`.
    pub guardiao: Vec<OsString>,
    /// Ambiente base dos processos (padrão: o deste processo).
    pub env: Option<BTreeMap<String, String>>,
    /// O shell dos terminais comuns (padrão: `$SHELL`, `/bin/bash`, `/bin/sh`).
    pub shell: Option<PathBuf>,
    /// Sessões novas, retomadas, copiadas e assumidas abrem nativas, a não ser que o pedido diga `Terminal`.
    pub nativo: bool,
    /// O mesmo, perguntado a cada abertura (a preferência "Abrir sessões em"); sem ele, vale [`Config::nativo`].
    pub nativo_padrao: Option<Fn0<bool>>,
    /// Variáveis a mais no ambiente das sessões (ex.: `ESCRITORIO_PORT` da portinha dos plugins deste app).
    pub env_extra: BTreeMap<String, String>,
    /// Argumentos a mais do `claude` nas sessões no terminal, pela pasta da sessão (ex.: o contexto das tarefas do
    /// projeto). Vão antes do resto (o `--resume` e o pedido).
    pub args_claude: Option<ArgsClaude>,
    /// As outras IAs (o ChatGPT e o Gemini do usuário, pelo servidor MCP do app; ver `ponte-ias`): os argumentos a mais
    /// do `claude` (`--mcp-config=<arquivo>` e `--append-system-prompt <guia>`), pela pasta da sessão, no terminal e na
    /// conversa nativa, em toda abertura (nova, continuar, retomar, bifurcar, assumir, restaurar). Perguntado a cada
    /// abertura; vazio (nenhuma IA ligada e instalada) não muda nada. O guia se junta ao `--append-system-prompt` que já
    /// houver ([`juntar_args`]).
    pub outras_ias: Option<ArgsClaude>,
    /// Remote Control do Claude Code nas sessões no terminal (`claude --remote-control <nome>`: dá para seguir a conversa
    /// pelo app Claude no celular ou em claude.ai/code; quem conecta é o Claude Code). Perguntado a cada abertura; o
    /// pedido de uma sessão nova pode dizer o contrário ([`NovaSessao::controle_remoto`]). Na conversa nativa, o mesmo
    /// pelo pedido `remote_control` logo depois do initialize.
    pub controle_remoto: Option<Fn0<bool>>,
    /// As sugestões de próximo pedido na conversa nativa (`--prompt-suggestions`: depois de cada turno, o Claude Code
    /// prevê o próximo pedido, gastando um pouco da cota do plano). Perguntado a cada abertura de uma sessão nativa;
    /// sem a função, desligado.
    pub sugestoes: Option<Fn0<bool>>,
    /// O nome da sessão no Remote Control, só quando o usuário escolheu um (renomear no app). Sem nome, quem dá o título
    /// é o Claude Code, como no `claude --remote-control` do shell: o nome da conversa (`/rename`, `-n`), senão o título
    /// automático dela, senão a última mensagem, e ele mesmo atualiza o título nas primeiras mensagens. Com nome, o
    /// título fica esse (o Claude Code para de dar título sozinho).
    pub nome_remoto: Option<NomeRemoto>,
    /// O começo do nome provisório que o Claude Code dá à sessão no Remote Control antes da primeira mensagem (a
    /// variável [`VAR_PREFIXO_REMOTO`]; o padrão dele é o nome do computador). Não troca a que o usuário já definiu.
    pub prefixo_remoto: Option<PrefixoRemoto>,
    /// O modo de permissão das conversas novas (a preferência "Modo de permissão inicial", o `initialPermissionMode` da
    /// extensão do VS Code), perguntado a cada abertura: vazio (ou sem a função) = o padrão do Claude Code, sem
    /// `--permission-mode`. As conversas retomadas voltam no modo que tinham ([`Config::memoria`]).
    pub modo_inicial: Option<Fn0<String>>,
    /// O modelo das conversas novas (a preferência "Modelo inicial": `fable`, `opus`, `sonnet[1m]`…), perguntado a cada
    /// abertura: vazio (ou sem a função) = o padrão do Claude Code, sem `--model`. As retomadas voltam com o que tinham.
    pub modelo_inicial: Option<Fn0<String>>,
    /// O esforço das conversas novas (a preferência "Esforço inicial": `low` … `max`), como o [`Config::modelo_inicial`]
    /// (`--effort`).
    pub esforco_inicial: Option<Fn0<String>>,
    /// O arquivo onde ficam o modo, o Remote Control, o modelo e o esforço de cada conversa ([`crate::memoria`]), na
    /// pasta de dados do app. `None` = só na memória (testes).
    pub memoria: Option<PathBuf>,
    /// O shell escolhido para os terminais comuns (programa e argumentos), perguntado a cada abertura; `None` (ou sem a
    /// função) = o automático ([`Config::shell`] e os padrões do sistema).
    pub escolha_de_shell: Option<EscolhaDeShell>,
    /// Os agentes do Escritório (para retomar, copiar, encerrar e assumir).
    pub agente: Option<BuscaAgente>,
    /// Sessões abertas agora (ficam de fora do "continuar conversa").
    pub sessoes_vivas: Option<Fn0<HashSet<String>>>,
    /// `<sessão>:<subagente>` aparece no Escritório? Então o pedido de permissão dele vai para ele, não para o principal.
    pub subagente_visivel: Option<crate::permissoes::Filtro>,
    /// Troca o guardião por outro jeito de abrir processos (testes).
    pub abridor: Option<Abridor>,
    /// Troca quem roda os comandos do `claude` das edições ([`Sessoes::editar`]; testes).
    pub rodador: Option<edicoes::Rodador>,
    /// Relógio (testes).
    pub agora: Option<Fn0<Ms>>,
    /// As sessões de outras IAs (o programa interativo da IA no lugar do Claude Code; ver [`outras_ias`]): o programa
    /// de cada tipo, pronto para abrir, perguntado a cada abertura e ao restaurar (`None` = não está pronta).
    pub programa_de_outra_ia: Option<ProgramaDeOutraIaFn>,
    /// Uma conversa nova saiu de outra (ver [`AoDerivar`]).
    pub ao_derivar: Option<AoDerivar>,
    /// O arquivo onde ficam as sessões de outras IAs abertas (o tipo, a pasta e a conta), para voltarem novas depois de
    /// o computador reiniciar ([`Sessoes::restaurar_outras_ias`]). `None` = não guarda.
    pub outras_ias_guardadas: Option<PathBuf>,
}

impl Config {
    /// Configuração padrão: guardiões em `$XDG_RUNTIME_DIR/escritorio-rs`, abertos pelo próprio executável.
    pub fn novo(claude_bin: impl Into<PathBuf>, contas: Vec<Conta>) -> Config {
        let exe = std::env::current_exe()
            .map(|p| {
                // o binário foi trocado (atualização) com o app aberto: o caminho de antes
                let s = p.to_string_lossy();
                match s.strip_suffix(" (deleted)") {
                    Some(antes) if !p.exists() => PathBuf::from(antes),
                    _ => p,
                }
            })
            .map(PathBuf::into_os_string)
            .unwrap_or_else(|_| OsString::from("escritorio-rs"));
        Config {
            pasta: comum::pasta_de_execucao(),
            claude_bin: claude_bin.into(),
            achar_claude: None,
            contas: Arc::new(move || contas.clone()),
            guardiao: vec![exe, OsString::from("guardiao")],
            env: None,
            shell: None,
            nativo: true,
            nativo_padrao: None,
            env_extra: BTreeMap::new(),
            args_claude: None,
            outras_ias: None,
            controle_remoto: None,
            sugestoes: None,
            nome_remoto: None,
            prefixo_remoto: None,
            modo_inicial: None,
            modelo_inicial: None,
            esforco_inicial: None,
            memoria: None,
            escolha_de_shell: None,
            agente: None,
            sessoes_vivas: None,
            subagente_visivel: None,
            abridor: None,
            rodador: None,
            agora: None,
            programa_de_outra_ia: None,
            outras_ias_guardadas: None,
            ao_derivar: None,
        }
    }
}

/// O que chega de um terminal para quem assinou.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Saida {
    Dados(String),
    Fim(i32),
}

/// Um terminal assinado: a tela atual (a sequência que a reconstrói num terminal novo do mesmo tamanho) e, depois, a
/// saída ao vivo.
pub struct Assinatura {
    pub tela: String,
    pub cols: u16,
    pub rows: u16,
    pub saida: Receiver<Saida>,
}

struct Pty {
    info: PtyInfo,
    proc: Arc<dyn Processo>,
    tela: Option<Tela>,
    assinantes: Vec<Sender<Saida>>,
    nativa: Option<SessaoNativa>,
    /// Terminal do Claude: os ajustes com que ele abriu (anotados na conversa quando o id dela aparece) e o que o
    /// transcript dizia da primeira vez (a sessão, o modo e o modelo; uma mudança depois disso é sua).
    abertura: Option<AjustesDaConversa>,
    visto: Option<(String, Option<String>, Option<String>)>,
    /// Sessão de outra IA: quando saiu algo no terminal que não foi eco do que a pessoa digitou (o "trabalhando") e
    /// quando a pessoa mexeu nele por último (teclas, tamanho).
    saida_em: Ms,
    entrada_em: Ms,
    /// Bifurcada só até uma mensagem ([`Abertura::ate`]): a de origem tem mais do que ela.
    cortada: bool,
}

#[derive(Default)]
struct Lista {
    ptys: Vec<(String, Arc<Mutex<Pty>>)>,
    seq: u64,
    /// Vagas prometidas a aberturas e tomadas em andamento.
    reservadas: usize,
}

/// Sessão aberta noutro terminal, conferida: o PID e o que o sistema diz dele.
struct Externo {
    pid: u32,
    proc: ProcInfo,
    conta: Conta,
    /// Sessão em segundo plano do Claude Code (`claude --bg`): o id dela no serviço do Claude.
    job: Option<String>,
}

struct Plano {
    cwd: String,
    conta: Conta,
    cols: u16,
    rows: u16,
}

#[derive(Default)]
struct Abertura {
    resume: Option<String>,
    from: Option<String>,
    fork: bool,
    prompt: Option<String>,
    nome: Option<String>,
    nativo: bool,
    /// Remote Control pedido (`None` = o padrão da configuração).
    remoto: Option<bool>,
    /// O agente de onde a sessão vem (o nome dela no Remote Control).
    agente: Option<String>,
    /// A conversa cujos ajustes valem, sem `resume` (retomar uma sessão que acabou antes da primeira mensagem).
    origem: Option<String>,
    /// A conversa volta só até aqui (o id da última entrada que fica; só na nativa).
    ate: Option<String>,
    /// A sessão nova sai desta, e aparece onde ela está ([`Config::ao_derivar`]). Sem ela, vale a pasta.
    lugar_de: Option<String>,
}

/// "Assumir" em andamento: pedidos repetidos do mesmo agente esperam o primeiro e recebem o mesmo resultado.
#[derive(Default)]
struct Tomada {
    resultado: Mutex<Option<Result<PtyInfo, Erro>>>,
    pronto: Condvar,
}

struct Interno {
    cfg: Config,
    abridor: Abridor,
    lista: Mutex<Lista>,
    registro: Arc<Mutex<Registro>>,
    eventos: Eventos,
    tomadas: Mutex<HashMap<String, Arc<Tomada>>>,
    agora: Fn0<Ms>,
    memoria: Arc<Memoria>,
    /// As sessões de outras IAs guardadas já voltaram ([`Sessoes::restaurar_outras_ias`]): o arquivo pode ser regravado.
    outras_prontas: std::sync::atomic::AtomicBool,
    /// O que foi gravado por último no arquivo das sessões de outras IAs.
    outras_gravadas: Mutex<Option<String>>,
    /// O executável do Claude Code em uso: o da configuração, ou o achado de novo por [`Config::achar_claude`].
    claude_bin: Mutex<PathBuf>,
}

/// As sessões vivas. Barato de clonar (todas as cópias são o mesmo gerente).
#[derive(Clone)]
pub struct Sessoes {
    int: Arc<Interno>,
}

fn trava<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn clamp(v: Option<u16>, min: u16, max: u16, padrao: u16) -> u16 {
    v.unwrap_or(padrao).clamp(min, max)
}

/// `path.resolve` de um caminho absoluto: tira `.` e `..` sem olhar o disco (no Windows, mantém o disco, `C:\`).
fn normalizar(p: &Path) -> PathBuf {
    let mut out = PathBuf::from("/");
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(n) => out.push(n),
            #[cfg(windows)]
            Component::Prefix(pre) => out = PathBuf::from(pre.as_os_str()),
            #[cfg(windows)]
            Component::RootDir => out.push(std::path::MAIN_SEPARATOR_STR),
            _ => {}
        }
    }
    out
}

#[cfg(unix)]
pub fn e_executavel(p: &Path) -> bool {
    p.is_file() && rustix::fs::access(p, rustix::fs::Access::EXEC_OK).is_ok()
}

/// No Windows, o que roda direto (sem o `cmd.exe`): um `.exe` ou `.com`. Os atalhos `.cmd` e `.bat` (o `claude` do npm)
/// ficam de fora: passar o pedido do usuário pelo `cmd.exe` exigiria escapar tudo o que ele interpreta.
#[cfg(windows)]
pub fn e_executavel(p: &Path) -> bool {
    p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("com"))
}

/// A data de `bin` (ou do que ele aponta, num link) é de depois de `desde`, com 2 s de folga (o relógio do arquivo e o
/// da sessão)?
pub(crate) fn claude_mudou(bin: &Path, desde: Ms) -> bool {
    let quando = std::fs::metadata(bin).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    quando.is_some_and(|d| d.as_millis() as Ms > desde + 2_000)
}

impl Sessoes {
    pub fn novo(cfg: Config) -> Sessoes {
        let eventos = Eventos::novo();
        let registro = Registro::novo(eventos.clone()).com_subagentes(cfg.subagente_visivel.clone());
        let agora: Fn0<Ms> = cfg.agora.clone().unwrap_or_else(|| Arc::new(js::agora_ms));
        let cfg_memoria = cfg.memoria.clone();
        let claude_bin = cfg.claude_bin.clone();
        let abridor: Abridor = cfg.abridor.clone().unwrap_or_else(|| {
            let comando = cfg.guardiao.clone();
            Arc::new(move |spec: &Spec| conexao::abrir_guardiao(&comando, spec).map(|c| c as Arc<dyn Processo>))
        });
        Sessoes {
            int: Arc::new(Interno {
                cfg,
                abridor,
                lista: Mutex::new(Lista::default()),
                registro: Arc::new(Mutex::new(registro)),
                eventos,
                tomadas: Mutex::new(HashMap::new()),
                agora,
                memoria: Arc::new(Memoria::nova(cfg_memoria)),
                outras_prontas: std::sync::atomic::AtomicBool::new(false),
                outras_gravadas: Mutex::new(None),
                claude_bin: Mutex::new(claude_bin),
            }),
        }
    }

    /// Avisos para a interface (lista, estado das nativas, pedidos de permissão, atividades). Cada chamada abre um canal.
    pub fn eventos(&self) -> Receiver<Evento> {
        self.int.eventos.assinar()
    }

    fn agora(&self) -> Ms {
        (self.int.agora)()
    }

    // ------------------------------------------------------------------ lista

    /// As sessões abertas (e as encerradas há menos de 10 min), na ordem em que abriram.
    pub fn listar(&self) -> Vec<PtyInfo> {
        let agora = self.agora();
        let lista: Vec<PtyInfo> = {
            let mut l = trava(&self.int.lista);
            let mut velhos = Vec::new();
            for (id, p) in &l.ptys {
                if trava(p).info.exited_at.is_some_and(|t| agora - t > EXITED_KEEP_MS) {
                    velhos.push(id.clone());
                }
            }
            l.ptys.retain(|(id, _)| !velhos.contains(id));
            l.ptys.iter().map(|(_, p)| trava(p).info.clone()).collect()
        };
        self.guardar_outras_ias(&lista);
        lista
    }

    fn achar(&self, id: &str) -> Result<Arc<Mutex<Pty>>, Erro> {
        trava(&self.int.lista).ptys.iter().find(|(i, _)| i == id).map(|(_, p)| p.clone()).ok_or_else(|| Erro::novo(404, tr!("terminal não encontrado")))
    }

    fn rodando(&self, id: &str) -> Result<Arc<Mutex<Pty>>, Erro> {
        let p = self.achar(id)?;
        if trava(&p).info.exited_at.is_some() {
            return Err(Erro::novo(409, tr!("o terminal já foi encerrado")));
        }
        Ok(p)
    }

    fn por_agente(&self, agente: &str) -> Option<Arc<Mutex<Pty>>> {
        let l = trava(&self.int.lista);
        l.ptys
            .iter()
            .find(|(_, p)| {
                let p = trava(p);
                p.info.agent_id == agente && p.info.exited_at.is_none()
            })
            .map(|(_, p)| p.clone())
    }

    /// O agente tem uma sessão do Claude aberta aqui que já acabou (o processo dele saiu)? O id do agente leva o PID do
    /// processo (`<conta>:<pid>`): esse agente acabou, mesmo que o escritório ainda não tenha visto.
    fn saiu_daqui(&self, agente: &str) -> bool {
        trava(&self.int.lista).ptys.iter().any(|(_, p)| {
            let p = trava(p);
            !p.info.shell && p.info.agent_id == agente && p.info.exited_at.is_some()
        })
    }

    fn tirar(&self, id: &str) {
        trava(&self.int.lista).ptys.retain(|(i, _)| i != id);
    }

    // ------------------------------------------------------------------ abrir

    /// Abre uma sessão nova do Claude Code na pasta, na conta pedida (ou na padrão). Com `prompt` (Novo agente), ela já
    /// começa com o pedido; `nome` é o nome da sessão (`claude -n`).
    pub fn criar(&self, p: NovaSessao) -> Result<PtyInfo, Erro> {
        if let Some(prompt) = &p.prompt
            && (len16(prompt) > 64 * 1024 || prompt.contains('\0'))
        {
            return Err(Erro::novo(400, tr!("pedido inválido")));
        }
        if let Some(nome) = &p.nome
            && (js::trim(nome).is_empty() || len16(nome) > 120 || nome.contains(['\0', '\n', '\r']))
        {
            return Err(Erro::novo(400, tr!("nome inválido")));
        }
        let (plano, _vaga) = self.planejar(&p.cwd, p.conta.as_deref(), p.cols, p.rows)?;
        self.abrir(plano, Abertura { prompt: p.prompt, nome: p.nome, nativo: self.nativo_para(p.modo), remoto: p.controle_remoto, ..Default::default() })
    }

    /// Conversa nativa nova (ver [`Sessoes::criar`]).
    pub fn criar_nativa(&self, mut p: NovaSessao) -> Result<PtyInfo, Erro> {
        p.modo = Some(ModoSessao::Nativo);
        self.criar(p)
    }

    /// O Claude Code de verdade num terminal (ver [`Sessoes::criar`]).
    pub fn criar_terminal(&self, mut p: NovaSessao) -> Result<PtyInfo, Erro> {
        p.modo = Some(ModoSessao::Terminal);
        self.criar(p)
    }

    /// Terminal comum, sem o Claude: o shell do sistema na pasta pedida, para rodar comandos. Mesmo guardião e mesmo
    /// limite dos terminais do Claude; o ambiente é o de uma sessão da conta (um `claude` rodado nele usa a mesma conta).
    pub fn criar_shell(&self, cwd: &str, conta: Option<&str>, cols: Option<u16>, rows: Option<u16>) -> Result<PtyInfo, Erro> {
        self.criar_shell_com(cwd, conta, cols, rows, None)
    }

    /// Como [`Sessoes::criar_shell`], com o shell pedido (o programa e os argumentos, de `shells::opcoes`; a setinha do
    /// "+" do painel) no lugar do escolhido nas Configurações. `None`, ou um que não existe mais: o das Configurações.
    pub fn criar_shell_com(&self, cwd: &str, conta: Option<&str>, cols: Option<u16>, rows: Option<u16>, shell: Option<(PathBuf, Vec<String>)>) -> Result<PtyInfo, Erro> {
        self.criar_shell_dizendo(cwd, conta, cols, rows, shell).map(|(info, _)| info)
    }

    /// Como [`Sessoes::criar_shell_com`], dizendo também com que programa (e argumentos) o shell abriu: o pedido, o das
    /// Configurações ou o automático. O app guarda para reabrir o terminal com o mesmo shell (depois de reiniciar o
    /// computador, por exemplo), mesmo que as Configurações mudem.
    pub fn criar_shell_dizendo(&self, cwd: &str, conta: Option<&str>, cols: Option<u16>, rows: Option<u16>, shell: Option<(PathBuf, Vec<String>)>) -> Result<(PtyInfo, (PathBuf, Vec<String>)), Erro> {
        let (plano, _vaga) = self.planejar(cwd, conta, cols, rows)?;
        let env = self.ambiente(&plano.conta);
        let valido = |(p, _): &(PathBuf, Vec<String>)| p.is_absolute() && e_executavel(p);
        let escolhido = shell.filter(valido).or_else(|| self.int.cfg.escolha_de_shell.as_ref().and_then(|f| f()).filter(valido));
        let (file, args) = match escolhido {
            Some(x) => x,
            None => (self.shell_bin(&env)?, Vec::new()),
        };
        let programa = (file.clone(), args.clone());
        let spec = Spec { file: file.to_string_lossy().into_owned(), args, cwd: plano.cwd.clone(), cols: plano.cols, rows: plano.rows, env, dir: self.int.cfg.pasta.clone(), modo: None };
        let proc = (self.int.abridor)(&spec).map_err(|e| Erro::novo(500, trf!("não consegui abrir o terminal: {e}", e)))?;
        let pid = proc.pid();
        let id = self.proximo_id(pid);
        let info = PtyInfo {
            id,
            pid,
            cwd: plano.cwd.clone(),
            account: plano.conta.id.clone(),
            agent_id: format!("shell:{pid}"),
            resumed: None,
            from_agent: None,
            forked_from: None,
            nativo: false,
            shell: true,
            started_at: self.agora(),
            exited_at: None,
            exit_code: None,
            outra_ia: None,
        };
        self.inserir_terminal(info.clone(), proc, plano.cols, plano.rows);
        self.int.eventos.emitir(Evento::Lista);
        Ok((info, programa))
    }

    /// A conversa mais recente da pasta na conta (fora as abertas agora), para o "continuar conversa".
    pub fn ultima_conversa(&self, cwd: &str, conta: Option<&str>) -> Result<Option<(String, Ms)>, Erro> {
        let (plano, _vaga) = self.planejar(cwd, conta, None, None)?;
        Ok(ultima_conversa(&plano.conta.dir, &plano.cwd, &self.vivas()))
    }

    /// Retoma a conversa mais recente da pasta (`claude --resume <sessão>`), na conta pedida.
    pub fn continuar_ultima(&self, cwd: &str, conta: Option<&str>, a: Abrir) -> Result<PtyInfo, Erro> {
        let (plano, _vaga) = self.planejar(cwd, conta, a.cols, a.rows)?;
        let (sessao, _) = ultima_conversa(&plano.conta.dir, &plano.cwd, &self.vivas()).ok_or_else(|| Erro::novo(404, tr!("nenhuma conversa anterior nesta pasta")))?;
        self.abrir(plano, Abertura { resume: Some(sessao), nativo: self.nativo_para(a.modo), ..Default::default() })
    }

    /// Retoma uma conversa qualquer da conta (`claude --resume <sessão>`) na pasta dela: o histórico da pasta, como o da
    /// extensão do VS Code. Já retomada aqui e ainda aberta: devolve essa (não abre a mesma conversa duas vezes).
    pub fn retomar_sessao(&self, cwd: &str, conta: Option<&str>, sessao: &str, a: Abrir) -> Result<PtyInfo, Erro> {
        if !e_id_de_sessao(sessao) {
            return Err(Erro::novo(400, tr!("sessão sem id válido para retomar")));
        }
        if let Some(p) = self.aberta_aqui(sessao) {
            return Ok(p);
        }
        let (plano, _vaga) = self.planejar(cwd, conta, a.cols, a.rows)?;
        if !conversa_gravada(&plano.conta.dir, sessao) {
            return Err(Erro::novo(404, tr!("conversa não encontrada nesta conta")));
        }
        self.abrir(plano, Abertura { resume: Some(sessao.to_string()), nativo: self.nativo_para(a.modo), ..Default::default() })
    }

    /// Conversa separada a partir de uma conversa qualquer da conta (`--resume <sessão> --fork-session`), na pasta dela.
    pub fn bifurcar_sessao(&self, cwd: &str, conta: Option<&str>, sessao: &str, a: Abrir) -> Result<PtyInfo, Erro> {
        if !e_id_de_sessao(sessao) {
            return Err(Erro::novo(400, tr!("sessão sem id válido para copiar")));
        }
        let (plano, _vaga) = self.planejar(cwd, conta, a.cols, a.rows)?;
        if !conversa_gravada(&plano.conta.dir, sessao) {
            return Err(Erro::novo(404, tr!("conversa não encontrada nesta conta")));
        }
        let sessao = Some(sessao.to_string());
        self.abrir(plano, Abertura { resume: sessao.clone(), fork: true, nativo: self.nativo_para(a.modo), lugar_de: sessao, ..Default::default() })
    }

    /// A sessão do Claude aberta aqui (e ainda rodando) que retomou a conversa.
    fn aberta_aqui(&self, sessao: &str) -> Option<PtyInfo> {
        let l = trava(&self.int.lista);
        l.ptys.iter().map(|(_, p)| trava(p)).find(|p| p.info.exited_at.is_none() && p.info.resumed.as_deref() == Some(sessao)).map(|p| p.info.clone())
    }

    /// Continua aqui a conversa de um agente parado (a sessão acabou), com `claude --resume <sessão>` na pasta e na
    /// conta dele. Se a sessão acabou antes da primeira mensagem, não há conversa gravada para retomar: abre uma
    /// sessão nova ali mesmo (sem `resumed`).
    pub fn retomar(&self, agente: &str, a: Abrir) -> Result<PtyInfo, Erro> {
        let ag = self.agente(agente).filter(|x| x.principal).ok_or_else(|| Erro::novo(404, tr!("agente não encontrado")))?;
        let cwd = ag.cwd.clone().ok_or_else(|| Erro::novo(409, tr!("pasta do agente desconhecida")))?;
        if !e_id_de_sessao(&ag.session_id) {
            return Err(Erro::novo(409, tr!("sessão sem id válido para retomar")));
        }
        {
            let l = trava(&self.int.lista);
            for (_, p) in &l.ptys {
                let p = trava(p);
                if p.info.exited_at.is_none() && p.info.resumed.as_deref() == Some(&ag.session_id) {
                    return Ok(p.info.clone());
                }
            }
        }
        let (plano, _vaga) = self.planejar(&cwd, Some(&ag.conta), a.cols, a.rows)?;
        let resume = conversa_gravada(&plano.conta.dir, &ag.session_id).then(|| ag.session_id.clone());
        let lugar_de = resume.is_none().then(|| ag.session_id.clone());
        self.abrir(plano, Abertura { resume, nativo: self.nativo_para(a.modo), agente: Some(ag.id), origem: Some(ag.session_id), lugar_de, ..Default::default() })
    }

    /// Conversa separada a partir da de um agente (`claude --resume <sessão> --fork-session`), na mesma pasta e conta,
    /// com todo o contexto, sem mexer na original. Num subagente (fork do /btw), copia a conversa principal dele. O Claude
    /// Code só grava a bifurcada na primeira mensagem dela: bifurcar uma ainda sem mensagens copia a de onde ela saiu.
    pub fn bifurcar(&self, agente: &str, a: Abrir) -> Result<PtyInfo, Erro> {
        let mut ag = self.agente(agente);
        if let Some(sub) = ag.as_ref().filter(|x| !x.principal) {
            ag = sub.pai.as_deref().and_then(|p| self.agente(p));
        }
        let ag = ag.filter(|x| x.principal).ok_or_else(|| Erro::novo(404, tr!("agente não encontrado")))?;
        let cwd = ag.cwd.clone().ok_or_else(|| Erro::novo(409, tr!("pasta do agente desconhecida")))?;
        if !e_id_de_sessao(&ag.session_id) {
            return Err(Erro::novo(409, tr!("sessão sem id válido para copiar")));
        }
        let (plano, _vaga) = self.planejar(&cwd, Some(&ag.conta), a.cols, a.rows)?;
        let gravada = |s: &String| conversa_gravada(&plano.conta.dir, s);
        let resume = Some(ag.session_id.clone())
            .filter(gravada)
            .or_else(|| self.bifurcada_de(&ag.id).filter(gravada))
            .ok_or_else(|| Erro::novo(409, tr!("a conversa ainda não tem mensagens para copiar")))?;
        self.abrir(plano, Abertura { resume: Some(resume), fork: true, nativo: self.nativo_para(a.modo), agente: Some(ag.id), lugar_de: Some(ag.session_id), ..Default::default() })
    }

    /// A sessão de onde a do agente, aberta aqui, foi bifurcada inteira.
    fn bifurcada_de(&self, agente: &str) -> Option<String> {
        let ptys: Vec<Arc<Mutex<Pty>>> = trava(&self.int.lista).ptys.iter().map(|(_, p)| p.clone()).collect();
        ptys.iter().map(|p| trava(p)).find(|p| p.info.agent_id == agente && !p.info.shell && !p.cortada).and_then(|p| p.info.forked_from.clone())
    }

    fn nativo_para(&self, modo: Option<ModoSessao>) -> bool {
        match modo {
            Some(ModoSessao::Terminal) => false,
            Some(ModoSessao::Nativo) => true,
            None => self.int.cfg.nativo_padrao.as_ref().map_or(self.int.cfg.nativo, |f| f()),
        }
    }

    /// O executável do Claude Code em uso.
    fn claude_bin(&self) -> PathBuf {
        trava(&self.int.claude_bin).clone()
    }

    /// O executável do Claude Code mudou (atualizado ou reinstalado: `npm install -g`, `claude update`) depois de
    /// `desde`? Uma sessão aberta antes continua com a versão de antes (os modelos novos, por exemplo, não aparecem
    /// nela) até abrir de novo. Lê só a data do arquivo.
    pub fn claude_mudou_depois(&self, desde: Ms) -> bool {
        claude_mudou(&self.claude_bin(), desde)
    }

    /// O executável do Claude Code; se o de agora não roda, procura de novo ([`Config::achar_claude`]) e fica com o
    /// novo, se ele rodar.
    fn claude_bin_que_roda(&self) -> PathBuf {
        let atual = self.claude_bin();
        if e_executavel(&atual) {
            return atual;
        }
        let Some(achar) = &self.int.cfg.achar_claude else { return atual };
        let novo = achar();
        if !e_executavel(&novo) {
            return atual;
        }
        *trava(&self.int.claude_bin) = novo.clone();
        novo
    }

    fn agente(&self, id: &str) -> Option<AgenteRef> {
        self.int.cfg.agente.as_ref().and_then(|f| f(id))
    }

    fn vivas(&self) -> HashSet<String> {
        self.int.cfg.sessoes_vivas.as_ref().map(|f| f()).unwrap_or_default()
    }

    fn proximo_id(&self, pid: u32) -> String {
        let mut l = trava(&self.int.lista);
        l.seq += 1;
        format!("p{}-{pid}", l.seq)
    }

    /// Valida o pedido de uma sessão nova e reserva uma vaga (devolvida quando a [`Vaga`] sai de cena).
    fn planejar(&self, cwd: &str, conta: Option<&str>, cols: Option<u16>, rows: Option<u16>) -> Result<(Plano, Vaga), Erro> {
        // Antes de tudo (o "assumir" encerra a sessão de lá depois daqui): um claude que não roda abriria um terminal que
        // sai na hora.
        let bin = self.claude_bin_que_roda();
        if !e_executavel(&bin) {
            return Err(Erro::novo(503, trf!("o executável do Claude Code não roda: {bin} (confira o ESCRITORIO_CLAUDE_BIN)", bin = bin.display())));
        }
        self.planejar_pasta(cwd, conta, cols, rows)
    }

    /// [`Sessoes::planejar`] sem o Claude Code (uma sessão de outra IA não precisa dele).
    fn planejar_pasta(&self, cwd: &str, conta: Option<&str>, cols: Option<u16>, rows: Option<u16>) -> Result<(Plano, Vaga), Erro> {
        let p = Path::new(cwd);
        if cwd.is_empty() || !p.is_absolute() {
            return Err(Erro::novo(400, tr!("informe a pasta do projeto (caminho absoluto)")));
        }
        let cwd = normalizar(p);
        if !cwd.is_dir() {
            return Err(Erro::novo(400, trf!("pasta não encontrada: {pasta}", pasta = cwd.display())));
        }
        let contas = (self.int.cfg.contas)();
        let conta = match conta {
            Some(id) => contas.iter().find(|c| c.id == id),
            None => contas.iter().find(|c| c.padrao).or(contas.first()),
        }
        .cloned()
        .ok_or_else(|| Erro::novo(400, tr!("conta desconhecida")))?;
        let mut l = trava(&self.int.lista);
        let rodando = l.ptys.iter().filter(|(_, p)| trava(p).info.exited_at.is_none()).count();
        if rodando + l.reservadas >= MAX_PTYS {
            return Err(Erro::novo(429, trf!("limite de {max} terminais abertos", max = MAX_PTYS)));
        }
        l.reservadas += 1;
        let vaga = Vaga { int: Arc::downgrade(&self.int) };
        Ok((Plano { cwd: cwd.to_string_lossy().into_owned(), conta, cols: clamp(cols, 20, 400, 100), rows: clamp(rows, 5, 200, 30) }, vaga))
    }

    /// Ambiente do Claude Code para uma conta (sem as variáveis de uma sessão-mãe, com a pasta da conta).
    fn ambiente(&self, conta: &Conta) -> BTreeMap<String, String> {
        let mut env: BTreeMap<String, String> = match &self.int.cfg.env {
            Some(e) => e.clone(),
            None => std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?))).collect(),
        };
        env.insert("TERM".into(), "xterm-256color".into());
        env.insert("COLORTERM".into(), "truecolor".into());
        for k in INHERITED_SESSION_VARS {
            env.remove(k);
        }
        // só a sessão nativa leva esta (o hook de permissões do app original sai de lado); não passa para os terminais
        env.remove(VAR_NATIVO);
        for (k, v) in &self.int.cfg.env_extra {
            env.insert(k.clone(), v.clone());
        }
        if conta.padrao {
            env.remove("CLAUDE_CONFIG_DIR");
        } else {
            env.insert("CLAUDE_CONFIG_DIR".into(), conta.dir.to_string_lossy().into_owned());
        }
        env
    }

    /// O começo dos nomes provisórios do Remote Control (o projeto), se o usuário não pôs o dele no ambiente.
    fn prefixo_remoto(&self, env: &mut BTreeMap<String, String>, cwd: &str) {
        if env.keys().any(|k| k.eq_ignore_ascii_case(VAR_PREFIXO_REMOTO)) {
            return;
        }
        if let Some(p) = self.int.cfg.prefixo_remoto.as_ref().and_then(|f| f(cwd)).map(|p| prefixo_limpo(&p)).filter(|p| !p.is_empty()) {
            env.insert(VAR_PREFIXO_REMOTO.into(), p);
        }
    }

    #[cfg(unix)]
    fn shell_bin(&self, env: &BTreeMap<String, String>) -> Result<PathBuf, Erro> {
        let pedido = self.int.cfg.shell.clone().or_else(|| env.get("SHELL").map(PathBuf::from));
        for c in [pedido, Some(PathBuf::from("/bin/bash")), Some(PathBuf::from("/bin/sh"))].into_iter().flatten() {
            if c.is_absolute() && e_executavel(&c) {
                return Ok(c);
            }
        }
        Err(Erro::novo(503, tr!("não achei um shell para abrir (defina SHELL)")))
    }

    /// No Windows: o shell da configuração; senão o PowerShell 7 (`pwsh`), o Windows PowerShell e, por fim, o `cmd.exe`
    /// (`%COMSPEC%`). O `$SHELL` do Git Bash (`/bin/bash`) não é um caminho do Windows: só vale se existir como está.
    #[cfg(windows)]
    fn shell_bin(&self, env: &BTreeMap<String, String>) -> Result<PathBuf, Erro> {
        let var = |k: &str| env.iter().find(|(c, _)| c.eq_ignore_ascii_case(k)).map(|(_, v)| v.clone());
        // separado só pelo ';' e sem aspas: uma aspa sem par no PATH (o `split_paths` juntaria o resto numa pasta só)
        // não esconde o `pwsh` das pastas seguintes
        let no_path = |nome: &str| -> Option<PathBuf> {
            var("PATH").and_then(|p| p.split(';').map(|d| d.trim().replace('"', "")).filter(|d| !d.is_empty()).map(|d| Path::new(&d).join(nome)).find(|f| e_executavel(f)))
        };
        let raiz = var("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        let candidatos = [
            self.int.cfg.shell.clone(),
            var("SHELL").map(PathBuf::from),
            no_path("pwsh.exe"),
            Some(Path::new(&raiz).join(r"System32\WindowsPowerShell\v1.0\powershell.exe")),
            var("COMSPEC").map(PathBuf::from),
            Some(Path::new(&raiz).join(r"System32\cmd.exe")),
        ];
        for c in candidatos.into_iter().flatten() {
            if c.is_absolute() && e_executavel(&c) {
                return Ok(c);
            }
        }
        Err(Erro::novo(503, tr!("não achei um shell para abrir (defina SHELL)")))
    }

    fn abrir(&self, plano: Plano, p: Abertura) -> Result<PtyInfo, Erro> {
        let lugar_de = p.lugar_de.clone();
        let info = if p.nativo { self.abrir_nativa(plano, p) } else { self.abrir_no_terminal(plano, p) }?;
        if let (Some(f), Some(origem)) = (&self.int.cfg.ao_derivar, lugar_de) {
            f(&info, &origem);
        }
        Ok(info)
    }

    fn abrir_no_terminal(&self, plano: Plano, p: Abertura) -> Result<PtyInfo, Erro> {
        let mut env = self.ambiente(&plano.conta);
        self.prefixo_remoto(&mut env, &plano.cwd);
        let ajustes = self.ajustes_da_abertura(&plano, &p);
        // o pedido vai depois de `--`: um pedido "doctor" ou "-x" continua sendo pedido
        let mut args: Vec<String> = self.int.cfg.args_claude.as_ref().map(|f| f(&plano.cwd)).unwrap_or_default();
        juntar_args(&mut args, self.args_outras_ias(&plano.cwd));
        if ajustes.remoto == Some(true) {
            let nome = p.nome.clone().or_else(|| self.int.cfg.nome_remoto.as_ref().and_then(|f| f(&plano.cwd, p.agente.as_deref())));
            args.push(arg_remoto(nome.as_deref()));
        }
        args.extend(ajustes.args());
        args.extend(match &p.resume {
            Some(r) => {
                let mut a = vec!["--resume".to_string(), r.clone()];
                if p.fork {
                    a.push("--fork-session".into());
                }
                a
            }
            None => {
                let mut a = Vec::new();
                if let Some(n) = &p.nome {
                    a.extend(["-n".to_string(), n.clone()]);
                }
                if let Some(pr) = p.prompt.as_ref().filter(|x| !js::trim(x).is_empty()) {
                    a.extend(["--".to_string(), pr.clone()]);
                }
                a
            }
        });
        let spec = Spec { file: self.claude_bin().to_string_lossy().into_owned(), args, cwd: plano.cwd.clone(), cols: plano.cols, rows: plano.rows, env, dir: self.int.cfg.pasta.clone(), modo: None };
        let proc = (self.int.abridor)(&spec).map_err(|e| Erro::novo(500, trf!("não consegui abrir o Claude Code: {e}", e)))?;
        let info = self.info_nova(&plano, proc.pid(), &p, false);
        let pty = self.inserir_terminal(info.clone(), proc, plano.cols, plano.rows);
        trava(&pty).abertura = Some(ajustes);
        self.int.eventos.emitir(Evento::Lista);
        Ok(info)
    }

    /// Os argumentos das outras IAs para uma sessão nesta pasta (vazio sem a função ou sem nenhuma ligada).
    fn args_outras_ias(&self, cwd: &str) -> Vec<String> {
        self.int.cfg.outras_ias.as_ref().map(|f| f(cwd)).unwrap_or_default()
    }

    /// Os ajustes com que a sessão abre: os lembrados da conversa (retomar, continuar, copiar, trocar de modo,
    /// assumir), senão o modo que o próprio Claude Code anotou no transcript dela; numa conversa nova, o modo inicial
    /// das Configurações. O Remote Control: o do pedido (Novo agente), senão o lembrado, senão o das Configurações.
    fn ajustes_da_abertura(&self, plano: &Plano, p: &Abertura) -> AjustesDaConversa {
        let origem = p.resume.as_deref().or(p.origem.as_deref());
        let mut a = origem.and_then(|s| self.int.memoria.ler(s)).unwrap_or_default();
        if a.modo.is_none() {
            a.modo = match (&p.resume, origem) {
                (Some(r), _) => modo_gravado(&plano.conta.dir, r),
                (None, None) => self.int.cfg.modo_inicial.as_ref().map(|f| f()),
                (None, Some(_)) => None,
            };
        }
        // a conversa nova: o modelo e o esforço das Configurações (as retomadas e as derivadas voltam com o que tinham)
        if p.resume.is_none() && origem.is_none() {
            let pref = |f: &Option<Fn0<String>>| f.as_ref().map(|f| f().trim().to_string()).filter(|v| !v.is_empty());
            a.modelo = a.modelo.or_else(|| pref(&self.int.cfg.modelo_inicial));
            a.esforco = a.esforco.or_else(|| pref(&self.int.cfg.esforco_inicial));
        }
        a.modo = a.modo.as_deref().and_then(modo_valido).map(String::from);
        a.modelo = a.modelo.filter(|m| modelo_valido(m));
        a.esforco = a.esforco.filter(|e| crate::nativo::protocolo::ESFORCOS.contains(&e.as_str()));
        a.remoto = Some(p.remoto.or(a.remoto).unwrap_or_else(|| self.int.cfg.controle_remoto.as_ref().is_some_and(|f| f())));
        a.em = 0;
        a
    }

    /// Os ajustes lembrados de uma conversa (o modo, o Remote Control, o modelo e o esforço com que ela volta).
    pub fn ajustes_da_conversa(&self, sessao: &str) -> Option<AjustesDaConversa> {
        self.int.memoria.ler(sessao)
    }

    /// Anota, nas conversas abertas aqui no terminal, o que o transcript mostra (o agente principal de cada uma, como o
    /// núcleo leu): da primeira vez que o id da conversa aparece, os ajustes com que ela abriu; depois, o modo e o
    /// modelo quando mudam (o Shift+Tab e o `/model` no Claude Code). Chamado a cada leitura do escritório.
    pub fn anotar_terminais(&self, agentes: &[AgentInfo]) {
        let ptys: Vec<Arc<Mutex<Pty>>> = trava(&self.int.lista).ptys.iter().map(|(_, p)| p.clone()).collect();
        for pty in ptys {
            let mut p = trava(&pty);
            if p.nativa.is_some() || p.info.shell || p.info.exited_at.is_some() {
                continue;
            }
            let Some(ag) = agentes.iter().find(|a| a.id == p.info.agent_id && a.kind == AgentKind::Main && e_id_de_sessao(&a.session_id)) else { continue };
            let modo = ag.permission_mode.as_deref().and_then(modo_valido).map(String::from);
            let modelo = ag.model.clone().filter(|m| modelo_valido(m));
            let mut d = AjustesDaConversa::default();
            match &mut p.visto {
                Some((s, m0, mo0)) if *s == ag.session_id => {
                    if modo.is_some() && modo != *m0 {
                        d.modo = modo.clone();
                        *m0 = modo;
                    }
                    if modelo.is_some() && modelo != *mo0 {
                        d.modelo = modelo.clone();
                        *mo0 = modelo;
                    }
                }
                _ => {
                    d = p.abertura.clone().unwrap_or_default();
                    p.visto = Some((ag.session_id.clone(), modo, modelo));
                }
            }
            if !d.vazio() {
                self.int.memoria.mudar(&ag.session_id, &d, (self.int.agora)());
            }
        }
    }

    /// Sessão nativa: o Claude no modo estruturado (sem pty), pelo guardião em modo tubo. O pedido do Novo agente vai como
    /// a primeira mensagem; o hook de permissões do app original fica de fora (VAR_NATIVO): os pedidos chegam pelo canal.
    fn abrir_nativa(&self, plano: Plano, p: Abertura) -> Result<PtyInfo, Erro> {
        let mut env = self.ambiente(&plano.conta);
        env.insert(VAR_NATIVO.into(), "1".into());
        env.entry(crate::nativo::protocolo::VAR_PONTOS.into()).or_insert_with(|| "true".into());
        self.prefixo_remoto(&mut env, &plano.cwd);
        // o Remote Control (do pedido, da conversa ou da preferência), como no terminal: pedido logo depois do initialize
        let ajustes = self.ajustes_da_abertura(&plano, &p);
        let remoto = ajustes.remoto == Some(true);
        let nome_remoto = if remoto { p.nome.clone().or_else(|| self.int.cfg.nome_remoto.as_ref().and_then(|f| f(&plano.cwd, p.agente.as_deref()))) } else { None };
        let sugestoes = self.int.cfg.sugestoes.as_ref().is_some_and(|f| f());
        let mut args = args_nativos(p.resume.as_deref(), p.fork, p.nome.as_deref(), &ajustes, sugestoes);
        if let Some(ate) = &p.ate {
            args.extend(["--resume-session-at".to_string(), ate.clone()]);
        }
        juntar_args(&mut args, self.args_outras_ias(&plano.cwd));
        let spec = Spec { file: self.claude_bin().to_string_lossy().into_owned(), args, cwd: plano.cwd.clone(), cols: plano.cols, rows: plano.rows, env, dir: self.int.cfg.pasta.clone(), modo: Some(MODO_TUBO.into()) };
        let proc = (self.int.abridor)(&spec).map_err(|e| Erro::novo(500, trf!("não consegui abrir o Claude Code: {e}", e)))?;
        let info = self.info_nova(&plano, proc.pid(), &p, true);
        let pty = self.inserir_nativa(info.clone(), proc, ajustes);
        {
            let mut g = trava(&pty);
            g.cortada = p.ate.is_some();
            if let Some(n) = g.nativa.as_mut() {
                n.iniciar();
                if remoto {
                    let _ = n.controle_remoto(true, nome_remoto.as_deref());
                }
                if let Some(prompt) = p.prompt.as_deref().filter(|x| !js::trim(x).is_empty()) {
                    let _ = n.enviar(prompt, Vec::new());
                }
            }
        }
        self.int.eventos.emitir(Evento::Lista);
        Ok(info)
    }

    fn info_nova(&self, plano: &Plano, pid: u32, p: &Abertura, nativo: bool) -> PtyInfo {
        let (resumed, forked_from) = match (&p.resume, p.fork) {
            (Some(r), true) => (None, Some(r.clone())),
            (Some(r), false) => (Some(r.clone()), None),
            (None, _) => (None, None),
        };
        PtyInfo {
            id: self.proximo_id(pid),
            pid,
            cwd: plano.cwd.clone(),
            account: plano.conta.id.clone(),
            agent_id: format!("{}:{pid}", plano.conta.id),
            resumed,
            from_agent: p.from.clone(),
            forked_from,
            nativo,
            shell: false,
            started_at: self.agora(),
            exited_at: None,
            exit_code: None,
            outra_ia: None,
        }
    }

    fn inserir_terminal(&self, info: PtyInfo, proc: Arc<dyn Processo>, cols: u16, rows: u16) -> Arc<Mutex<Pty>> {
        let pty = Arc::new(Mutex::new(Pty { info: info.clone(), proc: proc.clone(), tela: Some(Tela::nova(cols, rows)), assinantes: Vec::new(), nativa: None, abertura: None, visto: None, saida_em: 0, entrada_em: 0, cortada: false }));
        trava(&self.int.lista).ptys.push((info.id.clone(), pty.clone()));
        // terminal guardado: o guardião guarda o PtyInfo para reconectar com o mesmo id
        proc.registrar(&info);
        self.ligar(&pty, &proc);
        pty
    }

    fn inserir_nativa(&self, info: PtyInfo, proc: Arc<dyn Processo>, abertura: AjustesDaConversa) -> Arc<Mutex<Pty>> {
        let nativa = SessaoNativa::nova(
            proc.clone(),
            info.id.clone(),
            info.agent_id.clone(),
            info.cwd.clone(),
            self.int.registro.clone(),
            self.int.eventos.clone(),
            self.int.agora.clone(),
            self.int.memoria.clone(),
            abertura,
        );
        let pty = Arc::new(Mutex::new(Pty { info: info.clone(), proc: proc.clone(), tela: None, assinantes: Vec::new(), nativa: Some(nativa), abertura: None, visto: None, saida_em: 0, entrada_em: 0, cortada: false }));
        trava(&self.int.lista).ptys.push((info.id.clone(), pty.clone()));
        proc.registrar(&info);
        self.ligar(&pty, &proc);
        pty
    }

    /// Saída para a tela (ou a sessão nativa) e para quem assinou; fim do processo. Chamado sem o trinco da sessão: o que
    /// o processo guardou antes chega já.
    fn ligar(&self, pty: &Arc<Mutex<Pty>>, proc: &Arc<dyn Processo>) {
        let fraco: Weak<Mutex<Pty>> = Arc::downgrade(pty);
        let eventos = self.int.eventos.clone();
        let agora = self.int.agora.clone();
        proc.ligar(Box::new(move |m| {
            let Some(pty) = fraco.upgrade() else { return };
            let mut p = trava(&pty);
            match m {
                DoProcesso::Dados(d) => {
                    if let Some(n) = p.nativa.as_mut() {
                        n.dados(&d);
                        return;
                    }
                    if let Some(t) = p.tela.as_mut() {
                        t.escrever(d.as_bytes());
                    }
                    if p.info.outra_ia.is_some() {
                        let t = agora();
                        if t - p.entrada_em > outras_ias::ECO_MS {
                            p.saida_em = t;
                        }
                    }
                    p.assinantes.retain(|tx| tx.send(Saida::Dados(d.clone())).is_ok());
                }
                DoProcesso::Fim(code) => {
                    if p.info.exited_at.is_some() {
                        return;
                    }
                    p.info.exited_at = Some(agora());
                    p.info.exit_code = Some(code);
                    if let Some(n) = p.nativa.as_mut() {
                        n.saiu(code);
                    } else {
                        p.assinantes.retain(|tx| tx.send(Saida::Fim(code)).is_ok());
                    }
                    drop(p);
                    eventos.emitir(Evento::Lista);
                }
            }
        }));
    }

    // ------------------------------------------------------------------ guardiões que ficaram rodando

    /// Reencontra os guardiões que ficaram rodando (o app fechou e abriu de novo): voltam para a lista com o mesmo id e a
    /// mesma tela (a sessão nativa, com o estado remontado pelo diário e os pedidos em aberto de volta).
    pub fn adotar(&self) -> usize {
        let achados = conexao::achar_guardados(&self.int.cfg.pasta);
        self.adotar_processos(achados.into_iter().map(|a| (a.info, a.conexao as Arc<dyn Processo>, a.cols, a.rows)).collect())
    }

    /// [`Sessoes::adotar`] com processos já conectados (o `adopt(list)` do app original).
    pub fn adotar_processos(&self, lista: Vec<(PtyInfo, Arc<dyn Processo>, u16, u16)>) -> usize {
        let mut n = 0;
        for (info, proc, cols, rows) in lista {
            if self.achar(&info.id).is_ok() {
                continue;
            }
            let info = PtyInfo { exited_at: None, exit_code: None, ..info };
            if info.nativo {
                self.inserir_nativa(info.clone(), proc, AjustesDaConversa::default());
            } else {
                self.inserir_terminal(info.clone(), proc, cols, rows);
            }
            if let Some(seq) = info.id.strip_prefix('p').and_then(|r| r.split_once('-')).and_then(|(s, _)| s.parse::<u64>().ok()) {
                let mut l = trava(&self.int.lista);
                l.seq = l.seq.max(seq);
            }
            n += 1;
        }
        if n > 0 {
            self.int.eventos.emitir(Evento::Lista);
        }
        n
    }

    // ------------------------------------------------------------------ terminal

    /// Teclas para o terminal.
    pub fn entrada(&self, id: &str, dados: &str) -> Result<(), Erro> {
        if len16(dados) > ENTRADA_MAX {
            return Err(Erro::novo(400, tr!("entrada inválida")));
        }
        let p = self.rodando(id)?;
        let mut p = trava(&p);
        if p.nativa.is_some() {
            return Err(Erro::novo(409, tr!("sessão nativa: mande pela caixa de mensagem")));
        }
        p.entrada_em = self.agora();
        p.proc.escrever(dados);
        Ok(())
    }

    pub fn redimensionar(&self, id: &str, cols: u16, rows: u16) -> Result<(), Erro> {
        let p = self.rodando(id)?;
        let mut p = trava(&p);
        if p.nativa.is_some() {
            return Ok(());
        }
        let c = clamp(Some(cols), 20, 400, 100);
        let r = clamp(Some(rows), 5, 200, 30);
        // o programa redesenha a tela: não é ele trabalhando
        p.entrada_em = self.agora();
        p.proc.redimensionar(c, r);
        if let Some(t) = p.tela.as_mut() {
            t.redimensionar(c, r);
        }
        Ok(())
    }

    /// A tela atual e, depois, a saída ao vivo. Pode assinar quantas vezes quiser (várias janelas, troca de aba).
    pub fn assinar(&self, id: &str) -> Result<Assinatura, Erro> {
        let p = self.achar(id)?;
        let mut p = trava(&p);
        if p.nativa.is_some() {
            return Err(Erro::novo(409, tr!("sessão nativa: sem tela de terminal")));
        }
        let (tx, rx) = mpsc::channel();
        let t = p.tela.as_mut().map(|t| (t.serializar(), t.colunas() as u16, t.linhas() as u16)).unwrap_or_default();
        match p.info.exit_code.filter(|_| p.info.exited_at.is_some()) {
            Some(code) => {
                let _ = tx.send(Saida::Fim(code));
            }
            None => p.assinantes.push(tx),
        }
        Ok(Assinatura { tela: t.0, cols: t.1, rows: t.2, saida: rx })
    }

    /// Encerra o processo (ainda rodando) ou tira da lista (já encerrado).
    pub fn fechar(&self, id: &str) -> Result<(), Erro> {
        let p = self.achar(id)?;
        let rodando = trava(&p).info.exited_at.is_none();
        if rodando {
            trava(&p).proc.matar();
        } else {
            self.tirar(id);
            self.int.eventos.emitir(Evento::Lista);
        }
        Ok(())
    }

    /// App fechando: larga os guardiões sem encerrar as sessões (elas voltam com [`Sessoes::adotar`]).
    pub fn soltar(&self) {
        // a lista fica vazia daqui em diante: o arquivo das sessões de outras IAs fica como estava (elas voltam)
        self.int.outras_prontas.store(false, std::sync::atomic::Ordering::SeqCst);
        let ptys: Vec<Arc<Mutex<Pty>>> = std::mem::take(&mut trava(&self.int.lista).ptys).into_iter().map(|(_, p)| p).collect();
        for p in ptys {
            let mut p = trava(&p);
            p.assinantes.clear();
            if p.info.exited_at.is_none() {
                if let Some(n) = p.nativa.as_mut() {
                    n.soltar();
                }
                p.proc.soltar();
            }
        }
        trava(&self.int.registro).encerrar();
    }

    // ------------------------------------------------------------------ sessão nativa

    fn com_nativa<T>(&self, id: &str, f: impl FnOnce(&mut SessaoNativa) -> Result<T, Erro>) -> Result<T, Erro> {
        let p = self.achar(id)?;
        let mut p = trava(&p);
        let n = p.nativa.as_mut().ok_or_else(|| Erro::novo(409, tr!("não é uma sessão nativa")))?;
        f(n)
    }

    pub fn estado(&self, id: &str) -> Result<NativoEstado, Erro> {
        self.com_nativa(id, |n| Ok(n.estado()))
    }

    /// Mensagem sua ao Claude (com ele trabalhando, fica na fila até ele ler).
    pub fn nativo_enviar(&self, id: &str, texto: &str, imagens: Vec<Imagem>) -> Result<NativoNaFila, Erro> {
        self.com_nativa(id, |n| n.enviar(texto, imagens))
    }

    /// Faz uma pergunta ao Claude Code da sessão nativa e espera a resposta (até o prazo dela): chame fora da janela.
    pub fn perguntar(&self, id: &str, p: Pergunta) -> Result<serde_json::Value, Erro> {
        let (pedido, resposta) = self.com_nativa(id, |n| n.perguntar(&p))?;
        match resposta.recv_timeout(p.prazo()) {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(e)) => Err(Erro::novo(502, e)),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(Erro::novo(409, tr!("a sessão já foi encerrada"))),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                let _ = self.com_nativa(id, |n| {
                    n.desistir(&pedido);
                    Ok(())
                });
                Err(Erro::novo(504, tr!("o Claude Code não respondeu a tempo")))
            }
        }
    }

    /// Esc: para o que ele está fazendo (a mensagem na fila continua).
    pub fn interromper(&self, id: &str) -> Result<(), Erro> {
        self.com_nativa(id, |n| n.interromper())
    }

    pub fn mudar_modo(&self, id: &str, modo: &str) -> Result<(), Erro> {
        self.com_nativa(id, |n| n.mudar_modo(modo))
    }

    pub fn mudar_modelo(&self, id: &str, modelo: &str) -> Result<(), Erro> {
        self.com_nativa(id, |n| n.mudar_modelo(modelo))
    }

    /// O esforço da sessão nativa (só nesta sessão: nada é gravado nas configurações do Claude Code).
    pub fn mudar_esforco(&self, id: &str, nivel: &str) -> Result<(), Erro> {
        self.com_nativa(id, |n| n.mudar_esforco(nivel))
    }

    /// Liga ou desliga o Remote Control de uma sessão nativa (o pedido `remote_control`; quem conecta é o Claude Code).
    /// Ligando, o nome da sessão em claude.ai/code é o que o usuário deu ao agente; sem um, o Claude Code dá o título
    /// (ver [`Config::nome_remoto`]), como no terminal.
    pub fn controle_remoto(&self, id: &str, ligar: bool) -> Result<(), Erro> {
        let (cwd, agente) = {
            let p = self.achar(id)?;
            let p = trava(&p);
            (p.info.cwd.clone(), p.info.agent_id.clone())
        };
        let nome = if ligar { self.int.cfg.nome_remoto.as_ref().and_then(|f| f(&cwd, Some(&agente))) } else { None };
        self.com_nativa(id, |n| n.controle_remoto(ligar, nome.as_deref()))
    }

    /// O agente foi renomeado no app: nas conversas nativas dele abertas aqui com o Remote Control ligado, o nome vai
    /// para o Claude Code (`rename_session`), que troca o título no app do celular e em claude.ai/code (e grava o nome
    /// na conversa, como o `/rename`). No terminal não há como: o título de lá segue o do Claude Code (o `/rename`
    /// digitado nele vale) até a sessão ser reaberta com o nome novo. Devolve quantas sessões receberam o nome.
    pub fn renomear_remoto(&self, agente: &str, titulo: &str) -> usize {
        if js::trim(titulo).is_empty() {
            return 0;
        }
        let ptys: Vec<Arc<Mutex<Pty>>> = trava(&self.int.lista).ptys.iter().map(|(_, p)| p.clone()).collect();
        let mut n = 0;
        for pty in ptys {
            let mut p = trava(&pty);
            if p.info.agent_id != agente || p.info.exited_at.is_some() {
                continue;
            }
            if let Some(s) = p.nativa.as_mut().filter(|s| s.remoto_ligado())
                && s.renomear(titulo).is_ok()
            {
                n += 1;
            }
        }
        n
    }

    /// Troca a sessão de modo, continuando a mesma conversa: da nativa para o Claude Code de verdade num terminal (para o
    /// que só existe lá) ou de volta. Encerra o processo atual, espera ele sair e retoma (`--resume`) no outro modo. Antes
    /// da primeira mensagem não há conversa gravada para retomar: abre uma sessão nova na mesma pasta (uma bifurcada, outra
    /// bifurcada da mesma origem).
    pub fn trocar_modo(&self, id: &str, a: Abrir) -> Result<PtyInfo, Erro> {
        self.encerrar_e_abrir(id, a, true)
    }

    /// Fecha e abre de novo a sessão, no mesmo modo e na mesma conversa: vale o que o Claude Code só lê ao abrir (um
    /// servidor MCP ou um plugin novo, uma pasta a mais).
    pub fn reabrir(&self, id: &str) -> Result<PtyInfo, Erro> {
        self.encerrar_e_abrir(id, Abrir::default(), false)
    }

    /// Põe e tira uma pasta das que o Claude pode usar nesta conversa (`--add-dir`) e reabre a sessão com elas. O app
    /// lembra as pastas da conversa; nada é gravado nas configurações do Claude Code.
    pub fn mudar_pastas(&self, id: &str, por: Option<&str>, tirar: Option<&str>) -> Result<PtyInfo, Erro> {
        let sessao = self.sessao_do_pty(id)?;
        if let Some(p) = por
            && !(Path::new(p).is_absolute() && Path::new(p).is_dir())
        {
            return Err(Erro::novo(400, trf!("pasta não encontrada: {pasta}", pasta = p)));
        }
        let mut pastas = self.int.memoria.ler(&sessao).and_then(|a| a.pastas).unwrap_or_default();
        pastas.retain(|p| Some(p.as_str()) != tirar && Some(p.as_str()) != por);
        pastas.extend(por.map(str::to_string));
        self.int.memoria.mudar(&sessao, &AjustesDaConversa { pastas: Some(pastas), ..Default::default() }, self.agora());
        self.reabrir(id)
    }

    /// As pastas a mais que o app lembra desta conversa.
    pub fn pastas_a_mais(&self, id: &str) -> Vec<String> {
        self.sessao_do_pty(id).ok().and_then(|s| self.int.memoria.ler(&s)).and_then(|a| a.pastas).unwrap_or_default()
    }

    /// O id da conversa do Claude Code que roda neste terminal.
    fn sessao_do_pty(&self, id: &str) -> Result<String, Erro> {
        let pty = self.rodando(id)?;
        let (sessao, info) = {
            let p = trava(&pty);
            (p.nativa.as_ref().and_then(|n| n.leitor.session_id.clone()), p.info.clone())
        };
        sessao
            .or_else(|| self.agente(&info.agent_id).map(|a| a.session_id))
            .or(info.resumed)
            .filter(|s| e_id_de_sessao(s))
            .ok_or_else(|| Erro::novo(409, tr!("a sessão ainda não tem id: mande a primeira mensagem antes")))
    }

    /// Outra conversa, com tudo o que veio antes da mensagem `mensagem` (o id dela no transcript) e nada depois (o
    /// `/rewind`). A de agora continua como está. Antes da primeira mensagem, é uma conversa nova na mesma pasta.
    pub fn voltar_conversa(&self, id: &str, mensagem: &str) -> Result<PtyInfo, Erro> {
        let sessao = self.sessao_do_pty(id)?;
        let info = trava(&*self.rodando(id)?).info.clone();
        let (plano, _vaga) = self.planejar(&info.cwd, Some(&info.account), None, None)?;
        let base = Abertura { nativo: true, agente: Some(info.agent_id.clone()), lugar_de: Some(sessao.clone()), ..Default::default() };
        let a = match crate::ultima::antes_da_mensagem(&plano.conta.dir, &sessao, mensagem) {
            crate::ultima::Antes::Fica(ate) => Abertura { resume: Some(sessao), fork: true, ate: Some(ate), ..base },
            crate::ultima::Antes::Nada => Abertura { origem: Some(sessao), ..base },
            crate::ultima::Antes::Resumida => return Err(Erro::novo(409, tr!("a conversa foi resumida depois desta mensagem: o Claude Code só volta às que vieram depois do resumo"))),
            crate::ultima::Antes::NaoAchei => return Err(Erro::novo(404, tr!("não achei esta mensagem na conversa gravada"))),
        };
        self.abrir(plano, a)
    }

    /// Roda uma mudança (ou uma lista) do próprio `claude` na pasta e na conta da sessão e espera: chame fora da janela.
    pub fn editar(&self, id: &str, e: &Edicao) -> Result<serde_json::Value, Erro> {
        let info = trava(&*self.rodando(id)?).info.clone();
        let conta = (self.int.cfg.contas)().into_iter().find(|c| c.id == info.account).ok_or_else(|| Erro::novo(400, tr!("conta desconhecida")))?;
        let c = e.comando();
        let pasta = PathBuf::from(&info.cwd);
        let r = match &self.int.cfg.rodador {
            Some(f) => f(&c, &pasta),
            None => {
                let mut env = self.ambiente(&conta);
                env.remove("TRACEPARENT");
                edicoes::rodar(&self.claude_bin_que_roda(), &c, &pasta, &env)
            }
        };
        let t = r.map_err(|e| Erro::novo(500, trf!("não consegui rodar o Claude Code: {e}", e)))?;
        edicoes::ler(e, &c, &t).map_err(|e| Erro::novo(502, e))
    }

    fn encerrar_e_abrir(&self, id: &str, a: Abrir, trocar: bool) -> Result<PtyInfo, Erro> {
        let pty = self.rodando(id)?;
        if trava(&pty).info.outra_ia.is_some() {
            return Err(Erro::novo(409, tr!("a sessão de outra IA só abre no terminal")));
        }
        let (nativo, sessao, info, cortada) = {
            let p = trava(&pty);
            // trocando de modo, a nativa vai para o terminal e a do terminal fica nativa
            let nativo = p.nativa.is_some() != trocar;
            let sessao = p.nativa.as_ref().and_then(|n| n.leitor.session_id.clone());
            (nativo, sessao, p.info.clone(), p.cortada)
        };
        let sessao = sessao.or_else(|| self.agente(&info.agent_id).map(|a| a.session_id)).or(info.resumed.clone());
        let sessao = sessao.filter(|s| e_id_de_sessao(s)).ok_or_else(|| Erro::novo(409, tr!("a sessão ainda não tem id para abrir de novo")))?;
        trava(&pty).proc.matar();
        let saiu = || trava(&pty).info.exited_at.is_some();
        if !esperar(TAKEOVER_WAIT, saiu) {
            if procinfo::pid_alive(info.pid) {
                crate::filho::matar_pid(info.pid);
            }
            if !esperar(FORCE_WAIT, saiu) {
                return Err(Erro::novo(500, tr!("a sessão não encerrou para abrir de novo")));
            }
        }
        let falhou = |e: Erro| Erro::novo(500, trf!("a sessão foi encerrada, mas não abriu de novo ({e}); para continuar: claude --resume {sessao}", e, sessao));
        let (plano, _vaga) = self.planejar(&info.cwd, Some(&info.account), a.cols, a.rows).map_err(falhou)?;
        let gravada = conversa_gravada(&plano.conta.dir, &sessao);
        // sem nada gravado nem lembrado, valem os ajustes iniciais das Configurações, como em toda sessão nova
        let origem = (!gravada && self.int.memoria.ler(&sessao).is_some()).then(|| sessao.clone());
        let lugar_de = (!gravada).then(|| sessao.clone());
        // a bifurcada ainda sem mensagens não está gravada: bifurca de novo a de onde ela saiu, com o mesmo contexto
        let de_novo = info.forked_from.clone().filter(|s| !gravada && !cortada && conversa_gravada(&plano.conta.dir, s));
        let fork = de_novo.is_some();
        let resume = de_novo.or_else(|| gravada.then(|| sessao.clone()));
        self.abrir(plano, Abertura { resume, fork, origem, from: Some(info.agent_id.clone()), nativo, agente: Some(info.agent_id.clone()), lugar_de, ..Default::default() }).map_err(falhou)
    }

    // ------------------------------------------------------------------ permissões

    /// Os pedidos de permissão em aberto (completos, com os argumentos), na ordem de chegada.
    pub fn pedidos(&self) -> Vec<PermissionRequestInfo> {
        trava(&self.int.registro).todos()
    }

    /// Detalhe de um pedido em aberto.
    pub fn pedido(&self, id: &str) -> Option<PermissionRequestInfo> {
        trava(&self.int.registro).detalhe(id)
    }

    /// O pedido mais antigo de cada agente (sem os argumentos), com quantos esperam depois dele: o que vai no
    /// `AgentInfo.permission` (ver [`crate::permissoes::aplicar_permissao`]).
    pub fn pedidos_por_agente(&self) -> Vec<(String, PermissionRequestInfo)> {
        trava(&self.int.registro).por_agente()
    }

    /// Responde um pedido de permissão (aprovar, recusar, responder perguntas).
    pub fn responder(&self, pedido: &str, decisao: Decisao) -> ResultadoDecisao {
        let (r, entrega) = trava(&self.int.registro).decidir(pedido, &decisao, self.agora());
        if let Some((dono, desfecho)) = entrega
            && let Ok(p) = self.achar(&dono.pty)
            && let Some(n) = trava(&p).nativa.as_mut()
        {
            n.decidido(&dono.request_id, desfecho);
        }
        if r == ResultadoDecisao::Ok {
            // uma vaga no registro: os pedidos que esperavam entram
            let ptys: Vec<Arc<Mutex<Pty>>> = trava(&self.int.lista).ptys.iter().map(|(_, p)| p.clone()).collect();
            for p in ptys {
                if let Some(n) = trava(&p).nativa.as_mut() {
                    n.tentar_de_novo();
                }
            }
        }
        r
    }

    // ------------------------------------------------------------------ sessões de fora

    /// Encerra um agente principal. Aberto aqui: fecha a sessão (se ela já acabou aqui, não há o que encerrar). Aberto
    /// noutro terminal: encerra o processo, mas só se o registro de sessões da conta confirmar que aquele PID é aquela
    /// sessão (e o processo vivo começou quando o registro diz e é o Claude Code).
    pub fn encerrar_agente(&self, agente: &str) -> Result<(), Erro> {
        if let Some(p) = self.por_agente(agente) {
            trava(&p).proc.matar();
            return Ok(());
        }
        if self.saiu_daqui(agente) {
            return Ok(());
        }
        let ext = self.externo(agente)?;
        self.encerrar_externo(&ext).map_err(|e| Erro::novo(500, trf!("não consegui encerrar a sessão: {e}", e)))
    }

    /// Assume uma sessão aberta noutro terminal: encerra o processo de lá, espera ele sair e continua a mesma conversa aqui
    /// (`claude --resume <sessão>`, na pasta e na conta originais). O que pode impedir a sessão nova (pasta, conta, limite)
    /// é conferido antes de encerrar a de lá; pedidos repetidos esperam o primeiro.
    pub fn assumir(&self, agente: &str, a: Abrir) -> Result<PtyInfo, Erro> {
        let (tomada, minha) = {
            let mut t = trava(&self.int.tomadas);
            match t.get(agente) {
                Some(x) => (x.clone(), false),
                None => {
                    let x = Arc::new(Tomada::default());
                    t.insert(agente.to_string(), x.clone());
                    (x, true)
                }
            }
        };
        if !minha {
            let mut r = trava(&tomada.resultado);
            while r.is_none() {
                r = tomada.pronto.wait(r).unwrap_or_else(|e| e.into_inner());
            }
            return r.clone().unwrap_or_else(|| Err(Erro::novo(500, tr!("tomada perdida"))));
        }
        let r = self.tomar(agente, a);
        *trava(&tomada.resultado) = Some(r.clone());
        tomada.pronto.notify_all();
        trava(&self.int.tomadas).remove(agente);
        r
    }

    fn tomar(&self, agente: &str, a: Abrir) -> Result<PtyInfo, Erro> {
        if let Some(p) = self.por_agente(agente) {
            return Ok(trava(&p).info.clone());
        }
        if self.saiu_daqui(agente) {
            return Err(Erro::novo(409, tr!("esta sessão já acabou; para seguir com ela, use Continuar conversa")));
        }
        let ag = self.agente_principal(agente)?;
        if !e_id_de_sessao(&ag.session_id) {
            return Err(Erro::novo(409, tr!("sessão sem id válido para retomar")));
        }
        let cwd = ag.cwd.clone().ok_or_else(|| Erro::novo(409, tr!("não sei a pasta desta sessão")))?;
        // a vaga fica reservada enquanto a sessão de lá encerra
        let (plano, _vaga) = self.planejar(&cwd, Some(&ag.conta), a.cols, a.rows)?;
        let ext = self.externo(agente)?;
        self.encerrar_externo(&ext).map_err(|e| Erro::novo(500, trf!("não consegui encerrar a sessão no outro terminal: {e}", e)))?;
        let saiu = || !procinfo::pid_alive(ext.pid);
        if !esperar(TAKEOVER_WAIT, saiu) {
            // Não saiu a tempo: encerra à força (se ainda for o mesmo processo) e espera mais um pouco.
            if self.ainda_o_mesmo(ext.pid, &ext.proc) {
                crate::filho::matar_pid(ext.pid);
            }
            if !esperar(FORCE_WAIT, saiu) {
                return Err(Erro::novo(500, tr!("a sessão no outro terminal não encerrou nem à força; ela continua aberta lá")));
            }
        }
        let sessao = ag.session_id.clone();
        self.abrir(plano, Abertura { resume: Some(sessao.clone()), from: Some(agente.to_string()), nativo: self.nativo_para(a.modo), agente: Some(agente.to_string()), ..Default::default() })
            .map_err(|e| Erro::novo(500, trf!("a sessão foi encerrada no outro terminal, mas não abriu aqui ({e}); para continuar: claude --resume {sessao}", e, sessao)))
    }

    fn agente_principal(&self, id: &str) -> Result<AgenteRef, Erro> {
        let ag = self.agente(id).ok_or_else(|| Erro::novo(404, tr!("agente não encontrado")))?;
        if !ag.principal {
            return Err(Erro::novo(400, tr!("só dá para encerrar ou assumir o agente principal de uma sessão")));
        }
        Ok(ag)
    }

    /// Agente principal aberto fora do Escritório, confirmado pelo registro de sessões da conta (mesma sessão) e pelo
    /// sistema (o processo com esse PID começou quando o registro diz e é o Claude Code).
    fn externo(&self, agente: &str) -> Result<Externo, Erro> {
        let ag = self.agente_principal(agente)?;
        let sem = || Erro::novo(400, tr!("agente sem processo conhecido"));
        let (conta_id, pid) = ag.id.rsplit_once(':').ok_or_else(sem)?;
        let pid: u32 = pid.parse().ok().filter(|p| *p > 0 && pid.bytes().all(|b| b.is_ascii_digit())).ok_or_else(sem)?;
        if conta_id != ag.conta || conta_id.is_empty() {
            return Err(sem());
        }
        let conta = (self.int.cfg.contas)().into_iter().find(|c| c.id == ag.conta).ok_or_else(|| Erro::novo(400, tr!("conta desconhecida")))?;
        let fechada = || Erro::novo(409, tr!("a sessão não está mais aberta"));
        let texto = std::fs::read_to_string(conta.dir.join("sessions").join(format!("{pid}.json"))).map_err(|_| fechada())?;
        let r: Value = serde_json::from_str(&texto).map_err(|_| fechada())?;
        if r.get("sessionId").and_then(Value::as_str) != Some(ag.session_id.as_str()) {
            return Err(Erro::novo(409, tr!("o processo não é mais desta sessão")));
        }
        if !procinfo::pid_alive(pid) {
            return Err(fechada());
        }
        let reg = RegisteredProc { started_at: r.get("startedAt").and_then(Value::as_f64), proc_start: r.get("procStart").and_then(Value::as_str).map(str::to_string) };
        let proc = procinfo::read_proc_info(pid).ok_or_else(|| Erro::novo(409, tr!("não consegui conferir o processo desta sessão (talvez já tenha encerrado)")))?;
        if !procinfo::same_process(&reg, &proc) {
            return Err(Erro::novo(409, trf!("o processo {pid} não é mais esta sessão do Claude Code (registro antigo?)", pid)));
        }
        let job = (r.get("kind").and_then(Value::as_str) == Some("bg"))
            .then(|| r.get("jobId").and_then(Value::as_str))
            .flatten()
            .filter(|j| (1..=64).contains(&j.len()) && j.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
            .map(str::to_string);
        Ok(Externo { pid, proc, conta, job })
    }

    /// Encerra o processo de uma sessão aberta fora daqui. Sessão em segundo plano (`claude --bg`): pelo serviço do Claude
    /// (`claude stop`), senão ele a põe de pé de novo. Se o `claude stop` falhar, encerra o processo mesmo assim.
    fn encerrar_externo(&self, ext: &Externo) -> Result<(), String> {
        if let Some(job) = &ext.job
            && self.parar_fundo(job, &ext.conta).is_ok()
        {
            return Ok(());
        }
        crate::filho::encerrar_pid(ext.pid).map_err(|e| e.to_string())
    }

    fn parar_fundo(&self, job: &str, conta: &Conta) -> Result<(), String> {
        let mut filho = crate::sem_janela(&mut Command::new(self.claude_bin()))
            .args(["stop", job])
            .env_clear()
            .envs(self.ambiente(conta))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let limite = Instant::now() + Duration::from_secs(15);
        loop {
            match filho.try_wait() {
                Ok(Some(s)) if s.success() => return Ok(()),
                Ok(Some(s)) => return Err(trf!("claude stop saiu com {s}", s)),
                Ok(None) if Instant::now() < limite => thread::sleep(Duration::from_millis(50)),
                _ => {
                    // o processo que este app abriu agora, pelo PID dele
                    let _ = filho.kill();
                    let _ = filho.wait();
                    return Err(tr!("claude stop não respondeu").into());
                }
            }
        }
    }

    /// O processo `pid` ainda é o mesmo de `proc` (vivo, mesmo executável e mesmo início)?
    fn ainda_o_mesmo(&self, pid: u32, proc: &ProcInfo) -> bool {
        if !procinfo::pid_alive(pid) {
            return false;
        }
        procinfo::read_proc_info(pid).is_some_and(|agora| agora.name == proc.name && (agora.start_ms - proc.start_ms).abs() < 1_000)
    }
}

/// Uma vaga reservada no limite de terminais, devolvida ao sair de cena.
struct Vaga {
    int: Weak<Interno>,
}

impl Drop for Vaga {
    fn drop(&mut self) {
        if let Some(int) = self.int.upgrade() {
            let mut l = trava(&int.lista);
            l.reservadas = l.reservadas.saturating_sub(1);
        }
    }
}

/// Espera `cond` ficar verdadeira por até `ate` (de 100 em 100 ms).
/// Junta argumentos a mais do `claude` aos de uma sessão. O `--append-system-prompt` vale uma vez só na linha (o
/// último ganharia): um segundo se junta ao texto do primeiro, separado por uma linha em branco.
pub fn juntar_args(args: &mut Vec<String>, extra: Vec<String>) {
    const APPEND: &str = "--append-system-prompt";
    let mut it = extra.into_iter();
    while let Some(a) = it.next() {
        if a == APPEND
            && let Some(texto) = it.next()
        {
            match args.iter().position(|x| x == APPEND).filter(|i| i + 1 < args.len()) {
                Some(i) => {
                    let antes = std::mem::take(&mut args[i + 1]);
                    args[i + 1] = if antes.is_empty() { texto } else { format!("{antes}\n\n{texto}") };
                }
                None => args.extend([a, texto]),
            }
        } else {
            args.push(a);
        }
    }
}

/// `--remote-control=<nome>` (com `=`: o valor é opcional na linha do Claude Code, e um nome começando com "-" ou um
/// pedido logo depois não se confundem), ou só `--remote-control` sem um nome que preste. O nome vai numa linha só,
/// sem caracteres de controle, com até 60 caracteres.
pub fn arg_remoto(nome: Option<&str>) -> String {
    let limpo: String = nome.unwrap_or("").chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
    let limpo: String = limpo.chars().take(60).collect::<String>().trim().to_string();
    if limpo.is_empty() { "--remote-control".into() } else { format!("--remote-control={limpo}") }
}

/// O começo dos nomes provisórios do Remote Control: o Claude Code deixa só letras e números ASCII (o resto vira "-"),
/// então os acentos saem antes ("Escritório" fica "Escritorio", não "escrit-rio"). Até 40 caracteres.
pub fn prefixo_limpo(nome: &str) -> String {
    let sem: String = nome
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'Á' | 'À' | 'Â' | 'Ã' | 'Ä' | 'Å' => 'A',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'É' | 'È' | 'Ê' | 'Ë' => 'E',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'Í' | 'Ì' | 'Î' | 'Ï' => 'I',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'O',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'Ú' | 'Ù' | 'Û' | 'Ü' => 'U',
            'ç' => 'c',
            'Ç' => 'C',
            'ñ' => 'n',
            'Ñ' => 'N',
            c if c.is_ascii_alphanumeric() => c,
            _ => '-',
        })
        .collect();
    let partes: Vec<&str> = sem.split('-').filter(|p| !p.is_empty()).collect();
    partes.join("-").chars().take(40).collect::<String>().trim_end_matches('-').to_string()
}

fn esperar(ate: Duration, cond: impl Fn() -> bool) -> bool {
    let limite = Instant::now() + ate;
    loop {
        if cond() {
            return true;
        }
        if Instant::now() >= limite {
            return false;
        }
        thread::sleep(Duration::from_millis(100));
    }
}
