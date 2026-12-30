//! O estado do escritório que a interface desenha: o snapshot (salas, agentes, contas), o relógio e a linha do tempo
//! do agente aberto no painel. Vem do `nucleo` (lendo o `~/.claude*` direto, numa thread de fundo a cada segundo).
//!
//! Desenvolvimento: `ESCRITORIO_RS_SNAPSHOT=<arquivo.json>` (um snapshot fixo, para fotos de comparação).

use gpui::{App, AppContext, Context, Entity};
use nucleo::tipos::{Activity, AgentKind, AgentStatus, NativoEstado, OfficeSnapshot};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub fn agora_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// O núcleo ao vivo, que nasce numa thread de fundo (ler o `~/.claude*` leva ~1 s): a janela abre na hora, com a
/// última tela guardada, e quem pede o núcleo antes da hora espera por ele (sempre em segundo plano, nunca na tela).
pub struct NucleoAoVivo {
    m: Mutex<Option<nucleo::Escritorio>>,
    pronto: Condvar,
}

pub struct GuardaNucleo<'a>(MutexGuard<'a, Option<nucleo::Escritorio>>);

impl std::ops::Deref for GuardaNucleo<'_> {
    type Target = nucleo::Escritorio;
    fn deref(&self) -> &nucleo::Escritorio {
        self.0.as_ref().expect("núcleo pronto")
    }
}

impl std::ops::DerefMut for GuardaNucleo<'_> {
    fn deref_mut(&mut self) -> &mut nucleo::Escritorio {
        self.0.as_mut().expect("núcleo pronto")
    }
}

impl NucleoAoVivo {
    fn novo() -> Arc<NucleoAoVivo> {
        Arc::new(NucleoAoVivo { m: Mutex::new(None), pronto: Condvar::new() })
    }

    fn pronto_com(&self, n: nucleo::Escritorio) {
        if let Ok(mut g) = self.m.lock() {
            *g = Some(n);
            self.pronto.notify_all();
        }
    }

    /// O núcleo (espera ele ficar pronto). Só em segundo plano.
    pub fn lock(&self) -> Result<GuardaNucleo<'_>, ()> {
        let mut g = self.m.lock().map_err(|_| ())?;
        while g.is_none() {
            g = self.pronto.wait(g).map_err(|_| ())?;
        }
        Ok(GuardaNucleo(g))
    }
}

/// A última tela (o snapshot), guardada para a próxima abertura desenhar na hora.
fn arquivo_da_ultima_tela(dados: &Path) -> PathBuf {
    dados.join("ultima-tela.json")
}

fn ler_ultima_tela(dados: &Path) -> Option<OfficeSnapshot> {
    serde_json::from_slice(&std::fs::read(arquivo_da_ultima_tela(dados)).ok()?).ok()
}

/// Guarda a tela no máximo a cada 5 s (escreve num arquivo ao lado e troca, para nunca ficar pela metade).
fn guardar_ultima_tela(dados: &Path, snap: &OfficeSnapshot) {
    static ULTIMA: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
    let agora = agora_ms();
    if agora - ULTIMA.load(std::sync::atomic::Ordering::Relaxed) < 5_000 {
        return;
    }
    ULTIMA.store(agora, std::sync::atomic::Ordering::Relaxed);
    let Ok(json) = serde_json::to_vec(snap) else { return };
    let tmp = dados.join("ultima-tela.json.tmp");
    if std::fs::write(&tmp, json).is_ok() {
        let _ = std::fs::rename(&tmp, arquivo_da_ultima_tela(dados));
    }
}

/// De onde vêm os dados.
#[derive(Clone)]
pub enum Fonte {
    /// O núcleo, ao vivo (o normal), com as sessões abertas por este app.
    Nucleo(Arc<NucleoAoVivo>, sessoes::Sessoes, Arc<Mutex<OfficeSnapshot>>),
    /// Um snapshot fixo (fotos de comparação).
    Arquivo(PathBuf),
}

pub struct Escritorio {
    pub snapshot: OfficeSnapshot,
    /// Relógio da última atualização.
    pub agora: i64,
    pub fonte: Fonte,
    /// O agente aberto no painel e a linha do tempo longa dele.
    pub detalhe_de: Option<String>,
    pub historia: Vec<Activity>,
    /// O estado vivo de cada sessão nativa (id do pty).
    pub nativos: HashMap<String, NativoEstado>,
    /// O feed de atividade (os eventos mais recentes, do mais antigo para o mais novo).
    pub feed: Vec<nucleo::tipos::FeedItem>,
    /// A portinha dos plugins do Claude Code (mensagens da gaveta, quem precisa de você).
    pub portinha: Option<crate::plugins::Portinha>,
    /// A lista dos terminais (`snapshot.ptys`) já tem os guardiões que ficaram rodando, achados ao abrir o app: um
    /// terminal guardado que não está nela não existe mais (e volta novo, se a preferência deixar). Até lá, a lista pode
    /// ser a da última tela guardada.
    pub terminais_prontos: bool,
}

/// Avisos novos do núcleo (toasts, sons, notificação do sistema).
pub struct AvisosNovos(pub Vec<nucleo::tipos::Notice>);

impl gpui::EventEmitter<AvisosNovos> for Escritorio {}

impl Escritorio {
    pub fn novo(cx: &mut App) -> Entity<Escritorio> {
        let mut portinha = None;
        let mut ultima: Option<OfficeSnapshot> = None;
        // os guardiões achados ao abrir já entraram na lista (sem o núcleo ao vivo, não há o que esperar)
        let adotados = Arc::new(std::sync::atomic::AtomicBool::new(std::env::var_os("ESCRITORIO_RS_SNAPSHOT").is_some()));
        let fonte = if let Some(a) = std::env::var_os("ESCRITORIO_RS_SNAPSHOT") {
            Fonte::Arquivo(PathBuf::from(a))
        } else {
            let config = nucleo::Config::padrao();
            let casa = config.casa.clone();
            let dados = config.dados.clone();
            // a última tela, para desenhar já; o núcleo nasce em segundo plano e assume em seguida
            ultima = ler_ultima_tela(&dados);
            let snap = Arc::new(Mutex::new(ultima.clone().unwrap_or_default()));
            portinha = crate::plugins::abrir(snap.clone());
            let nucleo = NucleoAoVivo::novo();
            let sessoes = criar_sessoes(&casa, &dados, snap.clone(), nucleo.clone(), portinha.as_ref().map(|p| p.porta));
            let n2 = nucleo.clone();
            std::thread::Builder::new()
                .name("nucleo".into())
                .spawn(move || {
                    importar_do_app_atual(&config.dados, &config.casa);
                    n2.pronto_com(nucleo::Escritorio::novo(config));
                })
                .expect("thread do núcleo");
            // os terminais que ficaram abertos (o app fechou com eles vivos) voltam
            let s2 = sessoes.clone();
            let a2 = adotados.clone();
            std::thread::spawn(move || {
                s2.adotar();
                // as sessões de outras IAs cujo guardião morreu (o computador reiniciou) voltam novas, na mesma pasta
                s2.restaurar_outras_ias(true);
                a2.store(true, std::sync::atomic::Ordering::SeqCst);
            });
            Fonte::Nucleo(nucleo, sessoes, snap)
        };
        let ent = cx.new(|_| Escritorio {
            snapshot: ultima.unwrap_or_default(),
            agora: agora_ms(),
            fonte: fonte.clone(),
            detalhe_de: None,
            historia: Vec::new(),
            nativos: HashMap::new(),
            feed: Vec::new(),
            portinha: portinha.clone(),
            terminais_prontos: adotados.load(std::sync::atomic::Ordering::SeqCst),
        });
        // o estado das conversas nativas muda a todo instante (a resposta chegando): os avisos das sessões chegam aqui
        if let Fonte::Nucleo(_, sessoes, _) = &fonte {
            let rx = sessoes.eventos();
            let s = sessoes.clone();
            let fraca = ent.downgrade();
            cx.spawn(async move |cx| {
                let rx = Arc::new(Mutex::new(rx));
                loop {
                    let r = rx.clone();
                    let ev = cx.background_executor().spawn(async move { r.lock().ok()?.recv().ok() }).await;
                    let Some(ev) = ev else { break };
                    let estado = match &ev {
                        sessoes::Evento::Estado { id } => s.estado(id).ok().map(|e| (id.clone(), e)),
                        _ => None,
                    };
                    let ok = fraca.update(cx, |e: &mut Escritorio, cx: &mut Context<Escritorio>| {
                        if let Some((id, est)) = estado {
                            e.nativos.insert(id, est);
                        }
                        cx.notify();
                    });
                    if ok.is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        let fraca = ent.downgrade();
        cx.spawn(async move |cx| {
            loop {
                let detalhe_de = fraca.update(cx, |e: &mut Escritorio, _| e.detalhe_de.clone()).ok().flatten();
                // visto antes de ler: a lista lida depois disto já tem os guardiões adotados
                let prontos = adotados.load(std::sync::atomic::Ordering::SeqCst);
                let f = fonte.clone();
                let pt = portinha.clone();
                // a leitura (disco ou rede) roda numa thread de fundo: a interface nunca espera por ela
                let lido = cx.background_executor().spawn(async move { ler(&f, detalhe_de.as_deref(), pt.as_ref()) }).await;
                let Ok(()) = fraca.update(cx, |e: &mut Escritorio, cx: &mut Context<Escritorio>| {
                    if let Some((snap, agora, historia, nativos, feed, avisos)) = lido {
                        e.terminais_prontos |= prontos;
                        if !avisos.is_empty() {
                            cx.emit(AvisosNovos(avisos));
                        }
                        if let Some(f) = feed {
                            e.feed = f;
                        }
                        e.snapshot = snap;
                        e.agora = agora;
                        if let Some(h) = historia {
                            e.historia = h;
                        }
                        if let Some(n) = nativos {
                            e.nativos = n;
                        }
                    }
                    cx.notify();
                }) else {
                    break;
                };
                cx.background_executor().timer(Duration::from_secs(1)).await;
            }
        })
        .detach();
        ent
    }

    /// Um escritório fixo para os testes da interface (sem núcleo, sem sessões e sem ler nada do disco).
    #[cfg(test)]
    pub fn de_teste(snapshot: OfficeSnapshot, cx: &mut App) -> Entity<Escritorio> {
        cx.new(|_| Escritorio {
            snapshot,
            agora: agora_ms(),
            fonte: Fonte::Arquivo(PathBuf::new()),
            detalhe_de: None,
            historia: Vec::new(),
            nativos: HashMap::new(),
            feed: Vec::new(),
            portinha: None,
            terminais_prontos: true,
        })
    }

    /// Uma ação no núcleo (importar, renomear...), numa thread de fundo: a tela muda no próximo ciclo.
    pub fn no_nucleo(&self, f: impl FnOnce(&mut nucleo::Escritorio) + Send + 'static) {
        if let Fonte::Nucleo(n, _, _) = &self.fonte {
            let n = n.clone();
            std::thread::spawn(move || {
                if let Ok(mut e) = n.lock() {
                    f(&mut e);
                }
            });
        }
    }

    /// Roda no núcleo numa thread de fundo e devolve o resultado (None sem o núcleo ao vivo).
    pub fn com_nucleo<R: Send + 'static>(&self, cx: &App, f: impl FnOnce(&mut nucleo::Escritorio) -> R + Send + 'static) -> gpui::Task<Option<R>> {
        match &self.fonte {
            Fonte::Nucleo(n, _, _) => {
                let n = n.clone();
                cx.background_executor().spawn(async move { n.lock().ok().map(|mut e| f(&mut e)) })
            }
            _ => gpui::Task::ready(None),
        }
    }

    /// As sessões deste app (só com o núcleo ao vivo).
    pub fn sessoes(&self) -> Option<sessoes::Sessoes> {
        match &self.fonte {
            Fonte::Nucleo(_, s, _) => Some(s.clone()),
            _ => None,
        }
    }
}

/// O executável do Claude Code: ESCRITORIO_CLAUDE_BIN (caminho ou nome no PATH) ou o `claude` do PATH.
#[cfg(not(windows))]
pub fn claude_bin() -> PathBuf {
    let nome = std::env::var("ESCRITORIO_CLAUDE_BIN").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "claude".into());
    if nome.contains('/') {
        return PathBuf::from(nome);
    }
    std::env::var_os("PATH")
        .and_then(|p| std::env::split_paths(&p).map(|d| d.join(&nome)).find(|f| f.is_file()))
        .unwrap_or_else(|| PathBuf::from(nome))
}

/// O executável do Claude Code no Windows: ESCRITORIO_CLAUDE_BIN (caminho ou nome no PATH), o `claude.exe` do PATH (o de
/// agora, com o do registro: [`sessoes::ambiente::path_atual`]), o do instalador (`~\.local\bin`) ou o do npm
/// (`%APPDATA%\npm`). O `claude.cmd` do npm é só um atalho para o `claude.exe` de dentro do pacote: o app abre esse
/// `.exe` direto (pelo `cmd.exe`, o pedido do usuário teria de ser escapado para ele).
#[cfg(windows)]
pub fn claude_bin() -> PathBuf {
    let nome = std::env::var("ESCRITORIO_CLAUDE_BIN").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "claude".into());
    let caminho = Path::new(&nome);
    let do_npm = |cmd: &Path| -> Option<PathBuf> {
        let exe = cmd.parent()?.join(r"node_modules\@anthropic-ai\claude-code\bin\claude.exe");
        exe.is_file().then_some(exe)
    };
    let resolver = |f: PathBuf| -> Option<PathBuf> {
        match f.extension().map(|e| e.to_ascii_lowercase()) {
            Some(e) if e == "exe" || e == "com" => f.is_file().then_some(f),
            Some(e) if e == "cmd" || e == "bat" => f.is_file().then(|| do_npm(&f)).flatten(),
            _ => None,
        }
    };
    let candidatos = |base: PathBuf| -> Vec<PathBuf> {
        if base.extension().is_some() { vec![base] } else { ["exe", "cmd"].iter().map(|e| base.with_extension(e)).collect() }
    };
    if caminho.is_absolute() || nome.contains(['/', '\\']) {
        return candidatos(caminho.to_path_buf()).into_iter().find_map(resolver).unwrap_or_else(|| caminho.to_path_buf());
    }
    let casa = nucleo::contas::casa_do_ambiente(&nucleo::contas::ambiente_do_processo());
    let pastas: Vec<PathBuf> = std::env::split_paths(&sessoes::ambiente::path_atual()).collect();
    let npm = std::env::var_os("APPDATA").map(|a| Path::new(&a).join("npm"));
    pastas
        .into_iter()
        .chain([Path::new(&casa).join(r".local\bin")])
        .chain(npm)
        .flat_map(|d| candidatos(d.join(&nome)))
        .find_map(resolver)
        .unwrap_or_else(|| PathBuf::from(nome))
}

/// As sessões vivas (guardiões em `$XDG_RUNTIME_DIR/escritorio-rs`), ligadas ao snapshot do núcleo para achar agentes.
fn criar_sessoes(casa: &Path, dados: &Path, snap: Arc<Mutex<OfficeSnapshot>>, nucleo: Arc<NucleoAoVivo>, porta_plugins: Option<u16>) -> sessoes::Sessoes {
    let padrao = casa.join(".claude");
    let contas_de = {
        let snap = snap.clone();
        move || -> Vec<sessoes::Conta> {
            let s = snap.lock().map(|s| s.accounts.clone()).unwrap_or_default();
            s.into_iter().map(|c| sessoes::Conta { padrao: Path::new(&c.config_dir) == padrao, dir: PathBuf::from(c.config_dir), id: c.id }).collect()
        }
    };
    let mut cfg = sessoes::Config::novo(claude_bin(), contas_de());
    // o Claude Code reinstalado em outro lugar (do instalador próprio para o npm): a sessão seguinte acha o novo
    cfg.achar_claude = Some(Arc::new(claude_bin));
    cfg.contas = Arc::new(contas_de);
    // um Escritório de teste (outra pasta de dados) tem guardiões só dele: não adota as sessões do de verdade
    cfg.pasta = sessoes::pasta_dos_guardioes_do_app(dados, &casa.join(".local").join("share").join("escritorio-rs"));
    // decisão de 30/11/2026: as sessões abriam só no terminal (o Claude Code de verdade, a tela dele inteira). Desde
    // 06/12/2026 a conversa nativa (como a extensão do VS Code) é uma opção das Configurações ("Abrir sessões em"), com
    // o padrão no terminal; lida a cada sessão aberta. "Abrir no terminal" / "Abrir na conversa" trocam uma aberta.
    cfg.nativo = false;
    cfg.nativo_padrao = Some(Arc::new(|| crate::preferencias::Preferencias::carregar().sessoes_na_conversa()));
    // os plugins do Claude Code nas sessões daqui falam com a portinha desta janela (a porta que ela conseguiu abrir)
    if let Some(p) = porta_plugins {
        cfg.env_extra.insert("ESCRITORIO_PORT".into(), p.to_string());
    }
    // as tarefas do projeto: o Claude recebe onde fica a lista, o formato e as abertas (ver tarefas.rs)
    cfg.args_claude = Some(Arc::new(crate::tarefas::args_do_claude));
    // as outras IAs (o ChatGPT e o Gemini do usuário, pelo servidor MCP do app): ligadas nas Configurações, lidas a cada
    // sessão aberta; desligadas, nenhum argumento
    cfg.outras_ias = Some(Arc::new(crate::outras_ias::args_do_claude));
    // as Configurações valem na hora: lidas a cada sessão aberta (o arquivo é pequeno)
    cfg.controle_remoto = Some(Arc::new(|| crate::preferencias::Preferencias::carregar().controle_remoto));
    cfg.modo_inicial = Some(Arc::new(|| crate::preferencias::Preferencias::carregar().modo_inicial().to_string()));
    cfg.modelo_inicial = Some(Arc::new(|| crate::preferencias::Preferencias::carregar().modelo_inicial().to_string()));
    cfg.esforco_inicial = Some(Arc::new(|| crate::preferencias::Preferencias::carregar().esforco_inicial().to_string()));
    cfg.sugestoes = Some(Arc::new(|| crate::preferencias::Preferencias::carregar().sugestoes_de_pedido));
    // o modo, o Remote Control, o modelo e o esforço de cada conversa (voltam ao reabrir), na pasta de dados do app
    cfg.memoria = Some(dados.join("ajustes-das-conversas.json"));
    // as sessões de outras IAs (o Codex CLI, o agy, o Nemotron pelo Codex, no lugar do Claude Code): o programa de cada
    // tipo, montado na hora, e o arquivo onde ficam as abertas (para voltarem depois de reiniciar o computador)
    cfg.programa_de_outra_ia = Some(Arc::new(crate::outras_ias::programa_da_sessao));
    cfg.outras_ias_guardadas = Some(dados.join("sessoes-de-outras-ias.json"));
    let s0 = snap.clone();
    cfg.nome_remoto = Some(Arc::new(move |_cwd: &str, agente: Option<&str>| -> Option<String> {
        let s = s0.lock().ok()?;
        nome_remoto(&s, agente)
    }));
    let s3 = snap.clone();
    cfg.prefixo_remoto = Some(Arc::new(move |cwd: &str| -> Option<String> {
        let s = s3.lock().ok()?;
        nome_do_projeto(&s, cwd)
    }));
    let s1 = snap.clone();
    cfg.agente = Some(Arc::new(move |id: &str| {
        let s = s1.lock().ok()?;
        let a = s.agents.iter().find(|a| a.id == id)?;
        // a pasta da conversa (levada para outra sala, ela é retomada onde começou)
        let cwd = a.cwd.clone().or_else(|| s.rooms.iter().find(|r| r.id == a.room_id).map(|r| r.path.clone()));
        Some(sessoes::AgenteRef {
            id: a.id.clone(),
            principal: a.kind == AgentKind::Main,
            conta: a.account.clone(),
            session_id: a.session_id.clone(),
            cwd,
            pai: a.parent_id.clone(),
        })
    }));
    // a conversa que sai de outra (Bifurcar) aparece no projeto dela, mesmo se a pasta é de outro
    cfg.ao_derivar = Some(Arc::new(move |p: &nucleo::tipos::PtyInfo, origem: &str| {
        if let Ok(mut n) = nucleo.lock() {
            n.herdar_lugar(&p.agent_id, &p.account, origem);
        }
    }));
    let s2 = snap;
    cfg.sessoes_vivas = Some(Arc::new(move || {
        s2.lock().map(|s| s.agents.iter().filter(|a| a.status != AgentStatus::Offline).map(|a| a.session_id.clone()).collect()).unwrap_or_else(|_| HashSet::new())
    }));
    sessoes::Sessoes::novo(cfg)
}

/// O nome da sessão no Remote Control (o que aparece no app Claude do celular): só o que o usuário deu ao agente
/// (Renomear… no app). Sem ele, quem dá o título é o próprio Claude Code: o nome da conversa (`/rename`, `-n`), o
/// título automático dela ou a última mensagem, e ele atualiza o título nas primeiras mensagens. Mandar o nome que o
/// app mostra (o título, ou "Nova conversa" numa conversa que ainda não tem) prendia a sessão nesse nome: com um nome
/// dado, o Claude Code não troca mais o título sozinho (por isso o celular mostrava "Nova conversa" em tudo).
fn nome_remoto(s: &OfficeSnapshot, agente: Option<&str>) -> Option<String> {
    let a = s.agents.iter().find(|a| Some(a.id.as_str()) == agente)?;
    (a.nome_proprio && !a.name.trim().is_empty()).then(|| a.name.clone())
}

/// O nome do projeto da pasta (o começo do nome provisório que o Claude Code dá à sessão no Remote Control antes da
/// primeira mensagem); projeto que ainda não existe, o nome da pasta.
fn nome_do_projeto(s: &OfficeSnapshot, cwd: &str) -> Option<String> {
    let id = nucleo::modelo::salas::normalize_cwd(cwd);
    s.rooms
        .iter()
        .find(|r| r.id == id)
        .map(|r| r.name.clone())
        .filter(|n| !n.trim().is_empty())
        .or_else(|| Path::new(cwd).file_name().map(|n| n.to_string_lossy().into_owned()))
}

/// A sessão (`<conta>:<pid>`) roda sob o Escritório antigo (o guardião ou o servidor dele, em `escritorio/dist/server`)?
fn do_escritorio_antigo(id: &str) -> bool {
    let Some(pid) = id.rsplit(':').next().and_then(|p| p.parse::<u32>().ok()) else { return false };
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else { return false };
    let Some(pai) = stat.rsplit_once(')').and_then(|(_, r)| r.split_whitespace().nth(1)).and_then(|p| p.parse::<u32>().ok()) else { return false };
    std::fs::read(format!("/proc/{pai}/cmdline")).is_ok_and(|c| String::from_utf8_lossy(&c).contains("/escritorio/dist/server/"))
}

type Lido = (OfficeSnapshot, i64, Option<Vec<Activity>>, Option<HashMap<String, NativoEstado>>, Option<Vec<nucleo::tipos::FeedItem>>, Vec<nucleo::tipos::Notice>);

fn ler(f: &Fonte, detalhe_de: Option<&str>, portinha: Option<&crate::plugins::Portinha>) -> Option<Lido> {
    match f {
        Fonte::Nucleo(n, sessoes, compartilhado) => {
            let agora = agora_ms();
            // as sessões abertas aqui são "daqui" (aparecem sem precisar importar)
            let ptys = sessoes.listar();
            let mut daqui: HashSet<String> = ptys.iter().filter(|p| !p.shell).map(|p| p.agent_id.clone()).collect();
            // as sessões que o Escritório antigo abriu também são "do Escritório": aparecem sem precisar importar
            if let Ok(s) = compartilhado.lock() {
                daqui.extend(s.agents.iter().map(|a| a.id.as_str()).chain(s.externos.iter().map(|x| x.id.as_str())).filter(|id| do_escritorio_antigo(id)).map(String::from));
            }
            let outras = sessoes.sessoes_de_outras_ias();
            let mut e = n.lock().ok()?;
            e.definir_daqui(daqui);
            // as sessões de outras IAs viram agentes do outro time (o estado pela saída do terminal)
            e.office().sincronizar_outras_ias(&outras);
            // as mensagens que o plugin confirmou viram a atividade "Mensagem pelo Escritório" no agente
            if let Some(pt) = portinha {
                let entregues: Vec<crate::plugins::Entregue> = pt.entregues.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default();
                for en in entregues {
                    e.office().add_activity(&en.agente, en.atividade, false, Default::default());
                }
            }
            let mut snap = e.poll(agora).clone();
            let historia = detalhe_de.and_then(|id| e.detalhe(id)).map(|d| d.history);
            let feed = e.feed_recente(200);
            let avisos = e.avisos();
            let dados = e.pasta_de_dados().to_path_buf();
            drop(e);
            // os pedidos de permissão das conversas nativas entram nos agentes (ele passa a esperar você)
            for (agente, pedido) in sessoes.pedidos_por_agente() {
                if let Some(a) = snap.agents.iter_mut().find(|a| a.id == agente) {
                    sessoes::aplicar_permissao(a, Some(&pedido));
                }
            }
            // quem está com o plugin de mensagens conectado (a caixa "Mandar mensagem" da gaveta)
            if let Some(pt) = portinha
                && let Ok(mut m) = pt.mensagens.lock()
            {
                m.tick(&snap.agents, agora);
                for a in snap.agents.iter_mut() {
                    a.can_message = m.pode(&a.id, agora);
                }
            }
            // o que o transcript mostra das sessões no terminal daqui (o modo e o modelo) fica lembrado na conversa
            sessoes.anotar_terminais(&snap.agents);
            let nativos = ptys.iter().filter(|p| p.nativo).filter_map(|p| sessoes.estado(&p.id).ok().map(|e| (p.id.clone(), e))).collect();
            snap.ptys = ptys;
            if let Ok(mut c) = compartilhado.lock() {
                *c = snap.clone();
            }
            guardar_ultima_tela(&dados, &snap);
            Some((snap, agora, historia, Some(nativos), Some(feed), avisos))
        }
        Fonte::Arquivo(a) => {
            let t = std::fs::read_to_string(a).ok()?;
            match serde_json::from_str::<OfficeSnapshot>(&t) {
                // o snapshot gravado tem o relógio de quando foi tirado: os tempos ("trabalhando · 3 min") contam dele
                Ok(s) => {
                    let agora = if s.server_time > 0 { s.server_time } else { agora_ms() };
                    Some((s, agora, None, None, None, Vec::new()))
                }
                Err(e) => {
                    eprintln!("escritorio: snapshot ilegível ({}): {e}", a.display());
                    None
                }
            }
        }
    }
}

/// Os arquivos do app original que valem copiar na primeira vez: personagens, salas fixas (e os nomes delas), projetos,
/// títulos escolhidos, sessões de fora importadas e agentes parados. Os originais só são lidos.
const DO_APP_ATUAL: [&str; 6] = ["names.json", "pinned-rooms.json", "projetos.json", "titulos.json", "sessoes-de-fora.json", "agentes-guardados.json"];

/// Na primeira vez (pasta de dados sem nenhum desses arquivos), começa igual ao app original (`~/.escritorio`).
pub fn importar_do_app_atual(dados: &std::path::Path, casa: &std::path::Path) {
    let origem = casa.join(".escritorio");
    // o histórico do "Meu dia" (só na primeira vez que este app abre com a pasta de estatísticas vazia)
    nucleo::estatisticas::importar_historico(&origem.join("stats"), &dados.join("stats"));
    if !origem.is_dir() || DO_APP_ATUAL.iter().any(|f| dados.join(f).exists()) {
        return;
    }
    if std::fs::create_dir_all(dados).is_err() {
        return;
    }
    for f in DO_APP_ATUAL {
        let de = origem.join(f);
        if de.is_file() {
            let _ = std::fs::copy(&de, dados.join(f));
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn copia_do_app_atual_so_na_primeira_vez() {
        let base = std::env::temp_dir().join(format!("escritorio-rs-importar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let casa = base.join("casa");
        let dados = base.join("dados");
        std::fs::create_dir_all(casa.join(".escritorio")).unwrap();
        std::fs::write(casa.join(".escritorio/names.json"), "{\"a\":1}").unwrap();
        importar_do_app_atual(&dados, &casa);
        assert_eq!(std::fs::read_to_string(dados.join("names.json")).unwrap(), "{\"a\":1}");
        // depois da primeira vez, o que o app em Rust gravou fica
        std::fs::write(dados.join("names.json"), "{\"b\":2}").unwrap();
        importar_do_app_atual(&dados, &casa);
        assert_eq!(std::fs::read_to_string(dados.join("names.json")).unwrap(), "{\"b\":2}");
        let _ = std::fs::remove_dir_all(&base);
    }

    fn agente(id: &str, nome: &str, proprio: bool) -> nucleo::tipos::AgentInfo {
        serde_json::from_value(serde_json::json!({
            "id": id, "kind": "main", "roomId": "/x/loja", "name": nome, "nomeProprio": proprio, "look": "f", "role": "Agente principal",
            "sessionId": "s", "account": "acc", "status": "idle", "statusSince": 0, "startedAt": 0, "lastEventAt": 0,
            "recent": [], "tasks": [], "stats": { "toolCalls": 0, "tokensIn": 0, "tokensOut": 0, "subagents": 0 }, "seed": 1
        }))
        .unwrap()
    }

    #[test]
    fn remote_control_so_leva_o_nome_dado_no_app_e_o_projeto_vai_no_nome_provisorio() {
        let mut s = OfficeSnapshot {
            agents: vec![agente("acc:1", "Nova conversa", false), agente("acc:2", "Arrumar o carrinho", false), agente("acc:3", "Carrinho", true), agente("acc:4", "  ", true)],
            ..Default::default()
        };
        // "Nova conversa" (sem título ainda) e o título do Claude Code não vão: o Claude Code dá o título e o atualiza
        assert_eq!(nome_remoto(&s, Some("acc:1")), None);
        assert_eq!(nome_remoto(&s, Some("acc:2")), None);
        // o nome escolhido no app vai
        assert_eq!(nome_remoto(&s, Some("acc:3")).as_deref(), Some("Carrinho"));
        assert_eq!(nome_remoto(&s, Some("acc:4")), None);
        assert_eq!(nome_remoto(&s, Some("acc:9")), None);
        assert_eq!(nome_remoto(&s, None), None);
        // o projeto da pasta (o nome dado a ele), senão o nome da pasta
        s.rooms = vec![serde_json::from_value(serde_json::json!({"id": nucleo::modelo::salas::normalize_cwd("/x/loja"), "name": "Loja da Ana", "path": "/x/loja"})).unwrap()];
        assert_eq!(nome_do_projeto(&s, "/x/loja").as_deref(), Some("Loja da Ana"));
        assert_eq!(nome_do_projeto(&s, "/x/outra").as_deref(), Some("outra"));
    }
}
