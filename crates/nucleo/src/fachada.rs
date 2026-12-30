//! Fachada para a interface: junta as contas, o observador do Claude Code e o modelo do escritório num objeto só,
//! síncrono. A interface chama [`Escritorio::poll`] numa thread de fundo a cada ~1 s e desenha o snapshot.
//!
//! Os dados próprios (nomes, títulos, importadas, guardados, salas fixas, apelidos, projetos) ficam em
//! [`Config::dados`] (`~/.local/share/escritorio-rs` por padrão). `~/.claude*` só é lido.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::contas::{Ambiente, Contas, ambiente_do_processo, discover_claude_dirs};
use crate::modelo::apelidos::RoomAliases;
use crate::modelo::guardados::AgentesGuardados;
use crate::modelo::nomes::NameStore;
use crate::modelo::office::{AgentDetail, Office, OfficeDeps, RemoverSala, Visibilidade};
use crate::modelo::projetos::Projetos;
use crate::modelo::salas_fixas::{PinnedRoom, load_pinned_rooms, pin_room, pinned_in_file, unpin_room};
use crate::modelo::sessoes_de_fora::SessoesDeFora;
use crate::modelo::titulos::TitulosProprios;
use crate::tipos::{FeedItem, Ms, Notice, OfficeSnapshot};
use crate::watcher::{ClaudeWatcher, WatcherOptions, encode_cwd};

/// Intervalo de releitura dos metadados das contas.
const CONTAS_MS: Ms = 60_000;
/// Releitura do uso das contas (o tap de statusline grava a cada resposta).
const USO_MS: Ms = 5_000;
/// No máximo uma gravação dos arquivos próprios a cada tanto (o TS esperava 0,5–2 s).
const GRAVAR_MS: Ms = 2_000;
/// Avisos e feed guardados enquanto ninguém busca (a interface busca a cada ciclo).
const PENDENTES_MAX: usize = 500;

#[derive(Clone, Debug)]
pub struct Config {
    /// Pasta de dados DESTE app.
    pub dados: PathBuf,
    /// Pasta pessoal (para achar `~/.claude*`, os aliases do shell e o `~/.claude.json`).
    pub casa: PathBuf,
    /// Config dirs do Claude Code; None = descobrir (ESCRITORIO_CLAUDE_DIRS, `~/.claude*`, CLAUDE_CONFIG_DIR...).
    pub pastas_claude: Option<Vec<PathBuf>>,
    /// Variáveis lidas na detecção das contas (ESCRITORIO_CLAUDE_DIRS, CLAUDE_CONFIG_DIR, ESCRITORIO_ACCOUNTS).
    pub ambiente: Ambiente,
    /// No Docker os PIDs do registro são do host: não confere se estão vivos.
    pub em_docker: bool,
    /// Versão exibida (meta.version).
    pub versao: String,
    /// Terminal ligado (meta.terminal e meta.casa).
    pub terminal: bool,
    /// Sessões de fora: Some(true) = toda sessão aparece, Some(false) = só as daqui e as importadas, None = o que
    /// estiver gravado em `sessoes-de-fora.json` (padrão: só as daqui e as importadas).
    pub mostrar_todas: Option<bool>,
    /// Liga a separação das sessões de fora (sem ela, toda sessão aparece, como no app original sem o terminal).
    pub sessoes_de_fora: bool,
    /// Agentes abertos por este app já na abertura (ex.: terminais que sobreviveram ao app fechar). Depois, use
    /// [`Escritorio::definir_daqui`].
    pub daqui: HashSet<String>,
    /// Quanto do fim de cada transcript é lido ao abrir a sessão.
    pub tail_bytes: u64,
}

impl Config {
    /// O padrão: `~/.local/share/escritorio-rs` (ou `$XDG_DATA_HOME/escritorio-rs`), contas descobertas no `$HOME`.
    pub fn padrao() -> Self {
        let ambiente = ambiente_do_processo();
        let casa = PathBuf::from(crate::contas::casa_do_ambiente(&ambiente));
        let base = ambiente.get("XDG_DATA_HOME").filter(|x| crate::js::e_absoluto(x)).map(PathBuf::from).unwrap_or_else(|| casa.join(".local").join("share"));
        Self {
            dados: base.join("escritorio-rs"),
            casa,
            pastas_claude: None,
            ambiente,
            em_docker: false,
            versao: env!("CARGO_PKG_VERSION").into(),
            terminal: true,
            mostrar_todas: None,
            sessoes_de_fora: true,
            daqui: HashSet::new(),
            tail_bytes: 1024 * 1024,
        }
    }
}

pub struct Escritorio {
    config: Config,
    contas: Contas,
    watcher: ClaudeWatcher,
    office: Office,
    avisos: Vec<Notice>,
    feed: Vec<FeedItem>,
    contas_em: Ms,
    uso_em: Ms,
    gravado_em: Ms,
    /// O "Meu dia": tempo por status, contagens e esperas, gravados em `<dados>/stats`.
    estatisticas: crate::estatisticas::StatsTracker,
    /// O histórico de sessões (com os metadados guardados enquanto o transcript não muda).
    historico: crate::historico::Historico,
}

impl Escritorio {
    /// Monta tudo, lê os arquivos próprios e reconstrói as sessões abertas (sem avisos).
    pub fn novo(config: Config) -> Self {
        Self::novo_em(config, crate::js::agora_ms(), WatcherOptions::default())
    }

    /// Como [`Escritorio::novo`], com o relógio e as opções do observador dados (testes).
    pub fn novo_em(config: Config, agora: Ms, mut opts: WatcherOptions) -> Self {
        let casa = config.casa.to_string_lossy().into_owned();
        let dirs: Vec<String> = match &config.pastas_claude {
            Some(p) => p.iter().map(|d| d.to_string_lossy().into_owned()).collect(),
            None => discover_claude_dirs(&config.ambiente, &casa),
        };
        let mut contas = Contas::new(dirs, casa.clone(), config.ambiente.clone());
        let dados = &config.dados;
        let mut names = NameStore::new(Some(dados.join("names.json")));
        names.set_now(agora);
        names.load();
        let mut apelidos = RoomAliases::new(Some(dados.join("rooms.json")));
        apelidos.load();
        let pinned = load_pinned_rooms(&dados.join("pinned-rooms.json"));
        for r in &pinned {
            if let Some(n) = &r.name {
                apelidos.set_default(&r.path, n);
            }
        }
        let mut titulos = TitulosProprios::new(Some(dados.join("titulos.json")));
        titulos.load();
        let visibilidade = config.sessoes_de_fora.then(|| {
            let mut fora = SessoesDeFora::new(Some(dados.join("sessoes-de-fora.json")));
            fora.set_agora(agora);
            fora.load();
            if let Some(v) = config.mostrar_todas {
                fora.set_mostrar_todas_sem_gravar(v);
            }
            Visibilidade { daqui: config.daqui.clone(), fora }
        });
        let mut office = Office::new(OfficeDeps {
            names,
            apelidos: Some(apelidos),
            version: config.versao.clone(),
            started_at: agora,
            terminal: config.terminal,
            casa: Some(casa),
            pinned_rooms: pinned,
            guardados: Some(guardados_com_conversa(&contas, dados)),
            projetos: Some(Projetos::new(Some(dados.join("projetos.json")))),
            titulos: Some(titulos),
            visibilidade,
            now: agora,
        });
        office.set_contas(contas.list_com_uso(agora));
        opts.in_docker = config.em_docker;
        opts.tail_bytes = config.tail_bytes;
        let mut watcher = ClaudeWatcher::new(opts);
        watcher.boot(&mut office, &contas, agora);
        watcher.idle(&mut office);
        office.set_sources(watcher.sources(&contas));
        office.tick();
        let estatisticas = crate::estatisticas::StatsTracker::new(crate::estatisticas::StatsBook::new(Some(config.dados.join("stats"))), agora);
        let mut e = Self { config, contas, watcher, office, avisos: Vec::new(), feed: Vec::new(), contas_em: agora, uso_em: agora, gravado_em: agora, estatisticas, historico: Default::default() };
        e.fechar_revisao();
        e
    }

    /// Um ciclo: lê o registro e os transcripts, atualiza o escritório e devolve o snapshot (novo, se algo mudou).
    pub fn poll(&mut self, agora: Ms) -> &OfficeSnapshot {
        if agora - self.uso_em >= USO_MS {
            self.uso_em = agora;
            self.office.set_contas(self.contas.list_com_uso(agora));
        }
        if agora - self.contas_em >= CONTAS_MS {
            self.contas_em = agora;
            self.contas.refresh();
            self.office.set_contas(self.contas.list_com_uso(agora));
        }
        self.watcher.poll(&mut self.office, &self.contas, agora);
        self.watcher.idle(&mut self.office);
        self.office.set_sources(self.watcher.sources(&self.contas));
        self.office.tick();
        self.fechar_revisao();
        self.estatisticas.observe(self.office.snapshot(), agora);
        if agora - self.gravado_em >= GRAVAR_MS {
            self.gravar_pendentes();
            self.gravado_em = agora;
        }
        self.office.snapshot()
    }

    fn fechar_revisao(&mut self) {
        let r = self.office.commit();
        self.avisos.extend(r.notices);
        self.feed.extend(r.feed);
        if self.avisos.len() > PENDENTES_MAX {
            self.avisos.drain(..self.avisos.len() - PENDENTES_MAX);
        }
        if self.feed.len() > PENDENTES_MAX {
            self.feed.drain(..self.feed.len() - PENDENTES_MAX);
        }
    }

    /// O último snapshot.
    pub fn snapshot(&self) -> &OfficeSnapshot {
        self.office.snapshot()
    }

    /// Avisos novos desde a última chamada.
    pub fn avisos(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.avisos)
    }

    /// Atividades novas do feed desde a última chamada.
    pub fn feed(&mut self) -> Vec<FeedItem> {
        std::mem::take(&mut self.feed)
    }

    /// As últimas `n` atividades do feed (inclusive as do boot, em ordem cronológica).
    pub fn feed_recente(&self, n: usize) -> Vec<FeedItem> {
        self.office.recent_feed(n)
    }

    /// O agente (com o nome exibido) e a linha do tempo longa dele.
    pub fn detalhe(&mut self, agent_id: &str) -> Option<AgentDetail> {
        self.office.detail(agent_id)
    }

    /// O transcript de um agente: principal vivo (o de agora, depois de /clear), subagente, ou o parado (guardado).
    pub fn transcript_de(&self, agent_id: &str) -> Option<PathBuf> {
        if let Some(p) = self.watcher.transcript_path_of(agent_id) {
            return Some(p);
        }
        if !self.office.is_parked(agent_id) {
            return None;
        }
        let a = self.office.get(agent_id)?;
        let dir = &self.contas.find(&a.account)?.dir;
        // a pasta onde a conversa rodou (o Claude guarda o transcript por ela), mesmo levada para outra sala
        let cwd = a.cwd.as_deref().or_else(|| self.office.room_path(&a.room_id))?;
        Some(dir.join("projects").join(encode_cwd(cwd)).join(format!("{}.jsonl", a.session_id)))
    }

    /// Agentes abertos por este app (sempre aparecem, mesmo com as sessões de fora escondidas).
    pub fn definir_daqui(&mut self, ids: HashSet<String>) {
        self.office.definir_daqui(ids);
    }

    /// Renomeia a conversa de um agente principal (vazio volta ao título automático).
    pub fn renomear(&mut self, agent_id: &str, titulo: &str) -> Result<(), String> {
        self.office.renomear(agent_id, titulo)
    }

    /// Renomeia a sala da pasta (vazio volta ao padrão). Devolve o nome em uso.
    pub fn renomear_sala(&mut self, caminho: &str, nome: &str) -> Option<String> {
        let novo = self.office.deps.apelidos.as_mut().and_then(|a| a.set(caminho, nome));
        self.office.refresh_room_names();
        novo
    }

    pub fn importar_externo(&mut self, agent_id: &str) -> Result<(), String> {
        self.office.importar_externo(agent_id)
    }

    pub fn ignorar_externo(&mut self, agent_id: &str) -> Result<(), String> {
        self.office.ignorar_externo(agent_id)
    }

    /// Mostrar todas as sessões de fora sozinhas, ou só as importadas (gravado).
    pub fn configurar_externos(&mut self, mostrar_todas: bool) {
        self.office.configurar_externos(mostrar_todas);
    }

    /// Tira um agente parado (ou saindo) do escritório e da lista dos guardados (Remover).
    pub fn remover(&mut self, agent_id: &str) -> bool {
        self.office.forget(agent_id)
    }

    /// Remove a sala (só sem agente vivo nela) e a tira do arquivo das salas fixas.
    pub fn remover_sala(&mut self, room_id: &str) -> Result<(), RemoverSala> {
        let caminho = self.office.room_path(room_id).map(String::from);
        self.office.remover_sala(room_id)?;
        if let Some(c) = caminho {
            unpin_room(&self.config.dados.join("pinned-rooms.json"), &c);
        }
        Ok(())
    }

    /// Adicionar sala / Fixar sala: a pasta vai para o fim de `pinned-rooms.json` (com a conta dada; sem ela, a padrão)
    /// e a sala aparece já no snapshot, mesmo sem sessão. A que já existe só passa a ser fixa. Devolve o id da sala.
    pub fn fixar_sala(&mut self, caminho: &str, conta: Option<&str>) -> Result<String, String> {
        let caminho = crate::js::trim(caminho);
        if !crate::js::e_absoluto(caminho) || !Path::new(caminho).is_dir() {
            return Err(trf!("a pasta {caminho} não existe", caminho));
        }
        let id = crate::modelo::salas::normalize_cwd(caminho);
        // a sala que já existe fica com o caminho dela
        let path = self.office.room_path(&id).unwrap_or(&id).to_string();
        let conta = conta.map(str::trim).filter(|c| !c.is_empty());
        pin_room(&self.config.dados.join("pinned-rooms.json"), &path, None, conta).map_err(|e| {
            crate::log::aviso(&format!("Salas fixas: {e}"));
            tr!("não deu para gravar a lista dos projetos fixos").to_string()
        })?;
        let id = self.office.fixar(PinnedRoom { path, name: None, account: conta.map(String::from) });
        self.fechar_revisao();
        Ok(id)
    }

    /// Desafixar sala: sai de `pinned-rooms.json` e volta a sumir quando não tiver sessões (nada é apagado).
    pub fn desafixar_sala(&mut self, room_id: &str) -> bool {
        let Some(caminho) = self.office.room_path(room_id).map(String::from) else { return false };
        let arquivo = self.config.dados.join("pinned-rooms.json");
        if !unpin_room(&arquivo, &caminho) && pinned_in_file(&arquivo, &caminho) {
            // continua no arquivo (ilegível ou sem gravar): voltaria fixa ao reiniciar
            crate::log::aviso(&format!("Salas fixas: não consegui tirar a sala de {}.", arquivo.display()));
            return false;
        }
        let saiu = self.office.desafixar(room_id);
        self.fechar_revisao();
        saiu
    }

    /// Demitir um agente parado ou guardado: sai na hora (o trabalhando, a interface encerra a sessão antes e chama
    /// [`Escritorio::demitido`]).
    pub fn demitido(&mut self, agent_id: &str) -> bool {
        self.office.dismiss(agent_id)
    }

    /// Salva o personagem do projeto (o lápis do painel do agente).
    pub fn salvar_personagem(&mut self, agent_id: &str, nome: &str, seed: u32, parts: Option<serde_json::Map<String, serde_json::Value>>) -> Result<(), String> {
        let nome = nome.trim();
        if nome.is_empty() {
            return Err(tr!("Dê um nome ao personagem.").into());
        }
        self.office.set_character(agent_id, nome, seed, parts)
    }

    /// "Voltar ao sorteio".
    pub fn personagem_sorteado(&mut self, agent_id: &str) -> Result<(), String> {
        if self.office.reset_character(agent_id) { Ok(()) } else { Err(tr!("agente não encontrado").into()) }
    }

    // ------------------------------------------------------------ projetos dentro das salas

    /// A subpasta do projeto dentro da sala (`oasis/` → `oasis`), conferida: precisa existir e ser pasta, sem sair da
    /// sala por `..` nem por link.
    fn subpasta(&self, sala: &str, pasta: Option<&str>) -> Result<Option<String>, String> {
        let f = pasta.map(|p| p.trim().trim_matches('/')).unwrap_or("");
        if f.is_empty() {
            return Ok(None);
        }
        let raiz = self.office.room_path(sala).ok_or(tr!("projeto não encontrado"))?;
        let raiz_real = std::fs::canonicalize(raiz).map_err(|_| tr!("projeto não encontrado").to_string())?;
        let real = std::fs::canonicalize(raiz_real.join(f)).map_err(|_| trf!("a subpasta {f} não existe no projeto", f))?;
        let rel = real.strip_prefix(&raiz_real).map_err(|_| trf!("a subpasta {f} não existe no projeto", f))?;
        if !real.is_dir() {
            return Err(trf!("{f} não é uma pasta", f));
        }
        let rel = rel.to_string_lossy().to_string();
        Ok((!rel.is_empty()).then_some(rel))
    }

    pub fn criar_projeto(&mut self, sala: &str, nome: &str, pasta: Option<&str>) -> Result<crate::tipos::ProjectInfo, String> {
        if self.office.room_path(sala).is_none() {
            return Err(tr!("projeto não encontrado").into());
        }
        let pasta = self.subpasta(sala, pasta)?;
        let p = self.office.deps.projetos.as_mut().ok_or(tr!("grupos desligados"))?.criar(sala, nome, pasta.as_deref())?;
        self.office.projetos_mudaram(Some(sala));
        Ok(Projetos::info(&p))
    }

    /// Muda o nome e/ou a subpasta (`Some("")` tira a subpasta).
    pub fn editar_projeto(&mut self, id: &str, nome: Option<&str>, pasta: Option<&str>) -> Result<crate::tipos::ProjectInfo, String> {
        let sala = self.office.deps.projetos.as_ref().and_then(|p| p.get(id)).map(|p| p.sala.clone()).ok_or(tr!("grupo não encontrado"))?;
        let pasta = match pasta {
            None => None,
            Some(f) => Some(self.subpasta(&sala, Some(f))?.unwrap_or_default()),
        };
        let p = self.office.deps.projetos.as_mut().ok_or(tr!("grupos desligados"))?.editar(id, nome, pasta.as_deref())?.ok_or(tr!("grupo não encontrado"))?;
        self.office.projetos_mudaram(None);
        Ok(Projetos::info(&p))
    }

    /// Apaga o projeto; as conversas voltam para "Sem grupo".
    pub fn apagar_projeto(&mut self, id: &str) -> Result<(), String> {
        if !self.office.deps.projetos.as_mut().is_some_and(|p| p.apagar(id)) {
            return Err(tr!("grupo não encontrado").into());
        }
        self.office.projetos_mudaram(None);
        Ok(())
    }

    /// Põe a conversa principal no projeto (None = "Sem grupo"). Vale também para o terminal que acabou de abrir
    /// (id `conta:pid`, sem sessão ainda).
    pub fn atribuir_projeto(&mut self, agent_id: &str, projeto: Option<&str>) -> Result<(), String> {
        let sala_do_projeto = match projeto {
            Some(id) => Some(self.office.deps.projetos.as_ref().and_then(|p| p.get(id)).map(|p| p.sala.clone()).ok_or(tr!("grupo não encontrado"))?),
            None => None,
        };
        let a = self.office.get(agent_id).cloned();
        if let Some(a) = &a {
            if a.kind != crate::tipos::AgentKind::Main {
                return Err(tr!("só a conversa principal vai para um grupo (os subagentes vão junto)").into());
            }
            if sala_do_projeto.as_ref().is_some_and(|s| *s != a.room_id) {
                return Err(tr!("o grupo é de outro projeto").into());
            }
        } else if !regex_lite_conta_pid(agent_id) {
            return Err(tr!("agente não encontrado").into());
        }
        let (conta, sessao) = (a.as_ref().map(|a| a.account.clone()), a.as_ref().map(|a| a.session_id.clone()));
        self.office.deps.projetos.as_mut().ok_or(tr!("grupos desligados"))?.atribuir(agent_id, conta.as_deref(), sessao.as_deref(), projeto)?;
        self.office.mark_dirty();
        Ok(())
    }

    /// Leva a conversa principal para outra sala (e, se vier, para um projeto dela); os subagentes vão junto. A pasta
    /// da conversa não muda: ela continua rodando e é retomada onde começou.
    pub fn mover_para_sala(&mut self, agent_id: &str, sala: &str, projeto: Option<&str>) -> Result<(), String> {
        if let Some(id) = projeto {
            let do_projeto = self.office.deps.projetos.as_ref().and_then(|p| p.get(id)).map(|p| p.sala.clone()).ok_or(tr!("grupo não encontrado"))?;
            if do_projeto != crate::modelo::salas::normalize_cwd(sala) {
                return Err(tr!("o grupo é de outro projeto").into());
            }
        }
        self.office.mover_para_sala(agent_id, sala)?;
        if projeto.is_some() {
            self.atribuir_projeto(agent_id, projeto)?;
        }
        Ok(())
    }

    /// Uma conversa nova saiu da `origem` (a sessão): ela aparece onde a origem está, na sala para onde foi levada e no
    /// projeto dela, e não na sala da pasta. O terminal que acabou de abrir (id `conta:pid`) ainda não tem sessão: vale
    /// pelo id até ela aparecer.
    pub fn herdar_lugar(&mut self, agent_id: &str, conta: &str, origem: &str) {
        let Some(p) = &mut self.office.deps.projetos else { return };
        let (sala, projeto) = (p.sala_da_sessao(conta, origem), p.projeto_da_sessao(conta, origem));
        if let Some(sala) = sala {
            if self.office.get(agent_id).is_some() {
                let _ = self.office.mover_para_sala(agent_id, &sala);
            } else if let Some(p) = &mut self.office.deps.projetos {
                p.levar_para_sala(agent_id, None, None, Some(&sala));
            }
        }
        if projeto.is_some() {
            let _ = self.atribuir_projeto(agent_id, projeto.as_deref());
        }
    }

    /// As sessões dos últimos 7 dias de todas as contas (o histórico).
    pub fn sessoes_recentes(&mut self) -> Vec<crate::historico::SessaoRecente> {
        let snap = self.office.snapshot();
        let contas: Vec<(String, PathBuf)> = snap.accounts.iter().filter(|a| !a.config_dir.is_empty()).map(|a| (a.id.clone(), PathBuf::from(&a.config_dir))).collect();
        let agentes = snap.agents.clone();
        self.historico.listar(&contas, &agentes, crate::js::agora_ms())
    }

    /// Os dias com estatísticas (do mais recente; hoje sempre aparece).
    pub fn dias_com_estatisticas(&self) -> Vec<String> {
        self.estatisticas.dias(crate::js::agora_ms())
    }

    /// O "Meu dia" de um dia (AAAA-MM-DD, fuso local).
    pub fn estatisticas_do_dia(&self, dia: &str) -> Option<crate::estatisticas::DayStats> {
        self.estatisticas.dia(dia, crate::js::agora_ms())
    }

    /// O modelo, para o que a fachada ainda não expõe.
    pub fn office(&mut self) -> &mut Office {
        &mut self.office
    }

    pub fn pasta_de_dados(&self) -> &Path {
        &self.config.dados
    }

    /// Grava o que estiver pendente nos arquivos próprios (também ao sair).
    pub fn gravar_pendentes(&mut self) {
        let d = &mut self.office.deps;
        if d.names.pendente() {
            d.names.flush();
        }
        if let Some(g) = &mut d.guardados
            && g.pendente()
        {
            g.flush();
        }
        if let Some(p) = &mut d.projetos
            && p.pendente()
        {
            p.flush();
        }
    }
}

impl Drop for Escritorio {
    fn drop(&mut self) {
        self.gravar_pendentes();
    }
}

/// Os agentes guardados, sem os que não têm conversa gravada (a sessão acabou antes da primeira mensagem, ou o Claude
/// Code apagou a conversa): parados, eles não teriam o que continuar. Só lê o `~/.claude`.
fn guardados_com_conversa(contas: &Contas, dados: &Path) -> AgentesGuardados {
    let mut g = AgentesGuardados::new(Some(dados.join("agentes-guardados.json")));
    let fora = g.reter(|x| {
        // conta que não está aqui agora, ou sem `projects/` legível: na dúvida, fica
        let Some(c) = contas.find(&x.account) else { return true };
        let projects = c.dir.join("projects");
        let nome = format!("{}.jsonl", x.session_id);
        if projects.join(encode_cwd(&x.cwd)).join(&nome).is_file() {
            return true;
        }
        let Ok(pastas) = std::fs::read_dir(&projects) else { return true };
        pastas.flatten().any(|p| p.path().join(&nome).is_file())
    });
    if fora > 0 {
        crate::log::aviso(&format!("Agentes guardados: {fora} sem conversa gravada saíram da lista."));
    }
    g
}

/// `conta:pid` (o id de um terminal que acabou de abrir, antes de a sessão aparecer).
fn regex_lite_conta_pid(id: &str) -> bool {
    match id.rsplit_once(':') {
        Some((conta, pid)) => !conta.is_empty() && !conta.contains(['/', ':', ' ', '\t', '\n']) && !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()),
        None => false,
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::testes::l;
    use crate::testes::{PastaTemp, at};
    use crate::tipos::{AgentStatus, TerminalEntry};
    use serde_json::json;
    use std::fs;
    use std::sync::Arc;

    fn config(tmp: &PastaTemp) -> Config {
        Config {
            dados: tmp.dir.join("dados"),
            casa: tmp.dir.clone(),
            pastas_claude: Some(vec![tmp.dir.join(".claude")]),
            ambiente: Ambiente::new(),
            em_docker: false,
            versao: "teste".into(),
            terminal: true,
            mostrar_todas: None,
            sessoes_de_fora: true,
            daqui: HashSet::new(),
            tail_bytes: 1024 * 1024,
        }
    }

    /// A interface move o escritório para uma thread de fundo.
    #[test]
    fn escritorio_pode_ir_para_outra_thread() {
        fn envia<T: Send>() {}
        envia::<Escritorio>();
    }

    // Só do port: a fachada inteira, com pastas temporárias (nada de ~/.claude nem da pasta de dados real).
    #[test]
    fn fachada_le_as_sessoes_guarda_o_que_e_seu_e_acha_o_transcript() {
        let tmp = PastaTemp::nova();
        let conta = tmp.dir.join(".claude");
        fs::create_dir_all(conta.join("sessions")).unwrap();
        let agora = crate::js::agora_ms();
        let sid = "6f1c2d3e-0000-4000-8000-00000000abcd";
        let transcript = conta.join("projects").join(encode_cwd("/p/loja")).join(format!("{sid}.jsonl"));
        fs::create_dir_all(transcript.parent().unwrap()).unwrap();
        fs::write(&transcript, format!("{}\n{}\n", l::raw("ai-title", json!({ "aiTitle": "Carrinho" })), l::prompt("Arruma o carrinho", at(agora - 1_000)))).unwrap();
        fs::write(conta.join("sessions/4242.json"), json!({ "pid": 4242, "sessionId": sid, "cwd": "/p/loja", "startedAt": agora - 60_000, "status": "busy" }).to_string()).unwrap();
        let vivos = Arc::new(|pid: i64| pid == 4242);
        let opts = WatcherOptions { is_alive: Some(vivos), ..WatcherOptions::default() };

        // Sessão de fora (não aberta por este app): fica na lista à parte.
        let mut e = Escritorio::novo_em(config(&tmp), agora, opts.clone());
        let snap = e.snapshot().clone();
        assert!(snap.agents.is_empty());
        assert_eq!(snap.externos.iter().map(|x| (x.id.as_str(), x.name.as_str())).collect::<Vec<_>>(), [(".claude:4242", "Carrinho")]);
        assert_eq!(snap.meta.externos_mostrar_todas, Some(false));
        assert_eq!(snap.accounts[0].sessions, 1);
        // Escondida no boot, as atividades dela ficaram fora do feed (como no TS).
        assert!(e.feed_recente(10).is_empty());
        // Aberta "daqui": aparece e o transcript é achado.
        e.definir_daqui([".claude:4242".to_string()].into());
        let snap = e.poll(agora + 1_000).clone();
        let a = &snap.agents[0];
        assert_eq!((a.name.as_str(), a.status), ("Carrinho", AgentStatus::Working));
        // Daqui já na abertura: entra também no feed do boot.
        let tmp2 = PastaTemp::nova();
        let mut com_daqui = config(&tmp2);
        com_daqui.pastas_claude = Some(vec![conta.clone()]);
        com_daqui.daqui = [".claude:4242".to_string()].into();
        let outro = Escritorio::novo_em(com_daqui, agora, opts.clone());
        assert_eq!(outro.feed_recente(10).iter().map(|f| f.activity.detail.clone()).collect::<Vec<_>>(), [Some("Arruma o carrinho".to_string())]);
        drop(outro);
        assert_eq!(e.transcript_de(".claude:4242"), Some(transcript.clone()));
        let (_, ini) = crate::conversa::LeitorDeConversa::abrir(e.transcript_de(".claude:4242").unwrap());
        assert!(matches!(&ini.entries[..], [TerminalEntry::User { text, .. }] if text == "Arruma o carrinho"));
        // Renomear grava na pasta de dados deste app.
        e.renomear(".claude:4242", "Loja nova").unwrap();
        assert_eq!(e.poll(agora + 2_000).agents[0].name, "Loja nova");
        assert!(tmp.dir.join("dados/titulos.json").exists());
        // A sessão acaba: o agente fica parado (guardado) e o transcript dele continua achável.
        fs::remove_file(conta.join("sessions/4242.json")).unwrap();
        e.poll(agora + 3_000);
        e.poll(agora + 5_000);
        assert!(e.avisos().iter().any(|n| n.text.contains("encerrou a sessão")));
        e.poll(agora + 30_000);
        let parado = crate::modelo::guardados::id_guardado(".claude", sid);
        assert_eq!(e.snapshot().agents.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), [parado.as_str()]);
        assert_eq!(e.transcript_de(&parado), Some(transcript));
        drop(e);
        // Gravou os próprios arquivos (e nada na conta).
        for f in ["names.json", "agentes-guardados.json", "titulos.json"] {
            assert!(tmp.dir.join("dados").join(f).exists(), "{f}");
        }
        assert_eq!(fs::read_dir(&conta).unwrap().count(), 2);
        // Reiniciado: volta parado, com o nome que a pessoa deu.
        let e = Escritorio::novo_em(config(&tmp), agora + 40_000, opts);
        let a = &e.snapshot().agents[0];
        assert_eq!((a.id.as_str(), a.name.as_str(), a.guardado), (parado.as_str(), "Loja nova", true));
    }

    #[test]
    fn conversa_parada_levada_para_outra_sala_acha_o_transcript_pela_pasta() {
        let tmp = PastaTemp::nova();
        let conta = tmp.dir.join(".claude");
        fs::create_dir_all(conta.join("sessions")).unwrap();
        let agora = crate::js::agora_ms();
        let (sid, sid2) = ("6f1c2d3e-0000-4000-8000-00000000abcd", "7a1c2d3e-0000-4000-8000-00000000abcd");
        let transcript = conta.join("projects").join(encode_cwd("/p/loja")).join(format!("{sid}.jsonl"));
        fs::create_dir_all(transcript.parent().unwrap()).unwrap();
        fs::write(&transcript, format!("{}\n", l::prompt("Arruma o carrinho", at(agora - 1_000)))).unwrap();
        fs::write(conta.join("sessions/4242.json"), json!({ "pid": 4242, "sessionId": sid, "cwd": "/p/loja", "startedAt": agora - 60_000, "status": "busy" }).to_string()).unwrap();
        fs::write(conta.join("sessions/4343.json"), json!({ "pid": 4343, "sessionId": sid2, "cwd": "/p/outra", "startedAt": agora - 60_000, "status": "busy" }).to_string()).unwrap();
        let vivos = Arc::new(|pid: i64| pid == 4242 || pid == 4343);
        let opts = WatcherOptions { is_alive: Some(vivos), ..WatcherOptions::default() };
        let mut cfg = config(&tmp);
        cfg.daqui = [".claude:4242".to_string(), ".claude:4343".to_string()].into();
        let mut e = Escritorio::novo_em(cfg, agora, opts.clone());
        e.poll(agora + 1_000);
        e.mover_para_sala(".claude:4242", "/p/outra", None).unwrap();
        // a sessão acaba: parada na outra sala, o transcript continua o da pasta dela
        fs::remove_file(conta.join("sessions/4242.json")).unwrap();
        e.poll(agora + 3_000);
        e.poll(agora + 5_000);
        e.poll(agora + 30_000);
        let parado = crate::modelo::guardados::id_guardado(".claude", sid);
        let a = e.snapshot().agents.iter().find(|a| a.id == parado).cloned().unwrap();
        assert_eq!(a.room_id, "/p/outra");
        assert_eq!(e.transcript_de(&parado), Some(transcript.clone()));
        drop(e);
        // reiniciado também
        let e = Escritorio::novo_em(config(&tmp), agora + 40_000, opts);
        assert_eq!(e.snapshot().agents.iter().find(|a| a.id == parado).map(|a| a.room_id.as_str()), Some("/p/outra"));
        assert_eq!(e.transcript_de(&parado), Some(transcript));
    }

    #[test]
    fn a_conversa_bifurcada_aparece_no_projeto_da_origem() {
        let tmp = PastaTemp::nova();
        let conta = tmp.dir.join(".claude");
        fs::create_dir_all(conta.join("sessions")).unwrap();
        let agora = crate::js::agora_ms();
        let sid = |n: u32| format!("6f1c2d3e-0000-4000-8000-0000000{n:05}");
        let abrir = |pid: u32, cwd: &str| {
            fs::write(conta.join(format!("sessions/{pid}.json")), json!({ "pid": pid, "sessionId": sid(pid), "cwd": cwd, "startedAt": agora - 60_000, "status": "busy" }).to_string()).unwrap();
        };
        let id = |pid: u32| format!(".claude:{pid}");
        let opts = WatcherOptions { is_alive: Some(Arc::new(|_: i64| true)), ..WatcherOptions::default() };
        let mut cfg = config(&tmp);
        cfg.daqui = [4242, 4343, 5001, 5002, 5003, 5004].map(id).into();
        abrir(4242, "/p/geral");
        abrir(4343, "/p/portal");
        let mut e = Escritorio::novo_em(cfg, agora, opts.clone());
        e.poll(agora + 1_000);
        let onde = |e: &Escritorio, pid: u32| e.snapshot().agents.iter().find(|a| a.id == id(pid)).map(|a| (a.room_id.clone(), a.project.clone())).unwrap();

        // a origem está na sala da pasta: a bifurcada também
        e.herdar_lugar(&id(5001), ".claude", &sid(4242));
        abrir(5001, "/p/geral");
        e.poll(agora + 2_000);
        assert_eq!(onde(&e, 5001), ("/p/geral".into(), None));

        // levada para outra sala, num grupo dela: a bifurcada nasce lá, antes ou depois de o escritório a ver
        let grupo = e.criar_projeto("/p/portal", "Site", None).unwrap().id;
        e.mover_para_sala(&id(4242), "/p/portal", Some(&grupo)).unwrap();
        e.poll(agora + 3_000);
        let la = ("/p/portal".to_string(), Some(grupo.clone()));
        e.herdar_lugar(&id(5002), ".claude", &sid(4242));
        abrir(5002, "/p/geral");
        abrir(5003, "/p/geral");
        e.poll(agora + 4_000);
        assert_eq!(onde(&e, 5002), la);
        assert_eq!(onde(&e, 5003).0, "/p/geral");
        e.herdar_lugar(&id(5003), ".claude", &sid(4242));
        e.poll(agora + 5_000);
        assert_eq!(onde(&e, 5003), la);
        // a bifurcada da bifurcada
        e.herdar_lugar(&id(5004), ".claude", &sid(5002));
        abrir(5004, "/p/geral");
        e.poll(agora + 6_000);
        assert_eq!(onde(&e, 5004), la);

        // é dela: levada de volta, a origem não sai do lugar, e reiniciado cada uma está onde ficou
        e.mover_para_sala(&id(5002), "/p/geral", None).unwrap();
        e.poll(agora + 7_000);
        e.gravar_pendentes();
        drop(e);
        let mut cfg = config(&tmp);
        cfg.daqui = [4242, 5002, 5003].map(id).into();
        let e = Escritorio::novo_em(cfg, agora + 40_000, opts);
        assert_eq!(onde(&e, 4242), la);
        assert_eq!(onde(&e, 5002), ("/p/geral".into(), None));
        assert_eq!(onde(&e, 5003), la);
    }

    #[test]
    fn fixar_e_desafixar_sala_pela_fachada() {
        let tmp = PastaTemp::nova();
        fs::create_dir_all(tmp.dir.join(".claude")).unwrap();
        let pasta = tmp.dir.join("Meus Projetos").join("Análise");
        fs::create_dir_all(&pasta).unwrap();
        let agora = crate::js::agora_ms();
        let mut e = Escritorio::novo_em(config(&tmp), agora, WatcherOptions::default());
        assert!(e.snapshot().rooms.is_empty());
        // pasta que não existe: não entra
        assert!(e.fixar_sala(&tmp.dir.join("sumiu").to_string_lossy(), None).is_err());
        assert!(e.fixar_sala("relativa", None).is_err());
        // a pasta escolhida vira sala fixa já no snapshot, vazia, com o nome da pasta
        let id = e.fixar_sala(&pasta.to_string_lossy(), None).unwrap();
        let r = e.snapshot().rooms.iter().find(|r| r.id == id).cloned().expect("a sala aparece na hora");
        assert_eq!((r.name.as_str(), r.pinned, r.account.clone()), ("Análise", true, None));
        assert!(e.snapshot().agents.is_empty());
        let arquivo = tmp.dir.join("dados").join("pinned-rooms.json");
        let gravado = load_pinned_rooms(&arquivo);
        assert_eq!(gravado.iter().map(|p| p.path.as_str()).collect::<Vec<_>>(), [id.as_str()]);
        // de novo: não repete
        assert_eq!(e.fixar_sala(&pasta.to_string_lossy(), None), Ok(id.clone()));
        assert_eq!(load_pinned_rooms(&arquivo).len(), 1);
        // continua depois de um ciclo e ao reabrir
        e.poll(agora + 1_000);
        assert!(e.snapshot().rooms.iter().any(|r| r.id == id && r.pinned));
        drop(e);
        let mut e = Escritorio::novo_em(config(&tmp), agora + 2_000, WatcherOptions::default());
        assert!(e.snapshot().rooms.iter().any(|r| r.id == id && r.pinned));
        // desafixar: sai do arquivo e, sem sessões, do escritório (a pasta continua lá)
        assert!(e.desafixar_sala(&id));
        assert!(e.snapshot().rooms.is_empty());
        assert!(load_pinned_rooms(&arquivo).is_empty());
        assert!(pasta.is_dir());
        assert!(!e.desafixar_sala(&id));
    }

    #[test]
    fn sessao_encerrada_sem_mensagem_sai_da_sala_e_guardado_sem_conversa_some_ao_abrir() {
        let tmp = PastaTemp::nova();
        let conta = tmp.dir.join(".claude");
        fs::create_dir_all(conta.join("sessions")).unwrap();
        let agora = crate::js::agora_ms();
        let sid = "6f1c2d3e-0000-4000-8000-00000000abcd";
        fs::write(conta.join("sessions/4242.json"), json!({ "pid": 4242, "sessionId": sid, "cwd": "/p/loja", "startedAt": agora - 60_000, "status": "idle" }).to_string()).unwrap();
        let opts = WatcherOptions { is_alive: Some(Arc::new(|pid: i64| pid == 4242)), ..WatcherOptions::default() };
        let mut cfg = config(&tmp);
        cfg.daqui = [".claude:4242".to_string()].into();
        let mut e = Escritorio::novo_em(cfg.clone(), agora, opts.clone());
        assert_eq!(e.snapshot().agents.len(), 1);
        // encerrada sem nenhuma mensagem: o Claude Code não gravou a conversa; o agente sai, não fica parado
        fs::remove_file(conta.join("sessions/4242.json")).unwrap();
        e.poll(agora + 3_000);
        e.poll(agora + 5_000);
        e.poll(agora + 30_000);
        assert!(e.snapshot().agents.is_empty(), "{:?}", e.snapshot().agents.iter().map(|a| &a.id).collect::<Vec<_>>());
        drop(e);
        // um guardado de antes (de uma versão que guardava todos), sem a conversa: sai da lista ao abrir; o com conversa fica
        let outro = "7a1c2d3e-0000-4000-8000-00000000abcd";
        let gravada = conta.join("projects").join("-caminho-abreviado").join(format!("{outro}.jsonl"));
        fs::create_dir_all(gravada.parent().unwrap()).unwrap();
        fs::write(&gravada, "{}
").unwrap();
        let item = |s: &str| json!({ "account": ".claude", "sessionId": s, "cwd": "/p/loja", "name": "Ana", "look": "f", "seed": 1, "role": "Agente principal", "tasks": [], "startedAt": agora, "lastEventAt": agora });
        fs::write(tmp.dir.join("dados/agentes-guardados.json"), json!({ "agentes": [item(sid), item(outro)] }).to_string()).unwrap();
        let e = Escritorio::novo_em(cfg, agora + 40_000, opts);
        assert_eq!(e.snapshot().agents.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), [crate::modelo::guardados::id_guardado(".claude", outro)]);
        drop(e);
        let lido = fs::read_to_string(tmp.dir.join("dados/agentes-guardados.json")).unwrap();
        assert!(!lido.contains(sid) && lido.contains(outro), "{lido}");
        // e nada foi escrito na conta
        assert_eq!(fs::read_dir(&conta).unwrap().count(), 2);
    }
}
