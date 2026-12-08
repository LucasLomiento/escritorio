//! A IDE lembra o que estava aberto em cada projeto (como o VS Code): as abas na ordem, a ativa de cada grupo, quais
//! são provisórias, o editor dividido, o cursor e a rolagem de cada editor, o painel da esquerda (Arquivos,
//! Alterações...) e as pastas abertas na árvore. Fica em `<dados>/ide-abas.json`, um registro por pasta de sala (os 50
//! usados por último). Grava ~1 s depois de mudar, ao trocar de sala e ao fechar o app; lê ao abrir a sala na IDE.
//! O texto não salvo fica à parte, em `nao_salvos.rs` (a aba dele volta mesmo sem registro aqui, e com o arquivo
//! sumido); fora isso, arquivo que sumiu é pulado; arquivo corrompido é ignorado.

use super::{Aba, Ide, Painel, Vista, MAX_GRUPOS};
use gpui::{App, Context, Window};
use gpui_kit::component::input::{Position, RopeExt};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Quantos projetos ficam guardados (os usados por último).
pub const MAX_PROJETOS: usize = 50;
/// Quantas pastas abertas da árvore ficam guardadas por projeto.
const MAX_PASTAS: usize = 300;
const ARQUIVO: &str = "ide-abas.json";

/// Uma aba guardada.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AbaGuardada {
    /// Relativo à raiz da sala, com "/" (ou absoluto, a aba avulsa de um arquivo de fora).
    pub caminho: String,
    /// É o diff do arquivo: `Some(ref)` ("" = o último commit x o disco; senão, o commit).
    pub diff: Option<String>,
    /// O caminho antigo de um arquivo renomeado (o diff compara com ele).
    pub orig: Option<String>,
    pub grupo: usize,
    pub provisoria: bool,
    /// A prévia do Markdown aberta ao lado.
    pub previa: bool,
    /// Linha e coluna do cursor (a partir de 0).
    pub cursor: Option<(u32, u32)>,
    /// A rolagem vertical do editor (em pixels, <= 0).
    pub rolagem: Option<f64>,
    /// É a aba da sessão de um agente (`conversa_aba.rs`; sem caminho): volta se o agente ainda existe e não foi para
    /// outro lugar (o painel de baixo, uma janela). A da versão anterior, sem o agente, não volta.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub conversa: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agente: Option<String>,
    /// É a aba de um terminal comum (o id do pty; sem caminho): volta enquanto o shell ainda existir e não estiver no
    /// painel de baixo, com o nome dado em "Renomear…"; sem o shell, volta um novo igual (`guardado`: a pasta, a
    /// conta, o shell, a cor e o ícone; as versões anteriores só tinham o nome).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminal: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nome: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::painel::ou_nada")]
    pub guardado: Option<crate::painel::TerminalGuardado>,
    /// É a aba Git (`git_aba.rs`; sem caminho, uma por sala).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub git: bool,
}

impl AbaGuardada {
    /// O id da aba na IDE ("arquivo:caminho", "diff:ref:caminho", "conversa:agente" ou "shell:pty").
    pub fn id(&self) -> String {
        if self.git {
            return super::git_aba::ID_ABA.to_string();
        }
        if let Some(t) = &self.terminal {
            return super::id_do_terminal(t);
        }
        if self.conversa {
            return super::id_da_conversa(self.agente.as_deref().unwrap_or_default());
        }
        match &self.diff {
            None => format!("arquivo:{}", self.caminho),
            Some(r) => format!("diff:{r}:{}", self.caminho),
        }
    }
}

/// O que fica guardado de um projeto.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Registro {
    /// A pasta da sala (a chave; `chave()`).
    pub raiz: String,
    /// Quando foi usado por último (ms): os mais antigos saem quando passa de `MAX_PROJETOS`.
    pub em: i64,
    pub abas: Vec<AbaGuardada>,
    /// O id da aba ativa de cada grupo.
    pub ativas: Vec<Option<String>>,
    pub grupos: usize,
    pub grupo_foco: usize,
    /// O painel da esquerda ("Arquivos", "Alteracoes"...).
    pub painel: String,
    /// As pastas abertas na árvore.
    pub pastas: Vec<String>,
    /// A largura do grupo da esquerda (fração), com o editor dividido (None: metade).
    pub proporcao: Option<f32>,
}

impl Registro {
    /// O mesmo estado (sem olhar a hora).
    fn igual(&self, outro: &Registro) -> bool {
        Registro { em: 0, ..self.clone() } == Registro { em: 0, ..outro.clone() }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Arquivo {
    versao: u32,
    projetos: Vec<Registro>,
}

/// A chave de um projeto: a pasta com "/", sem a barra do fim (no Windows, sem diferença de maiúsculas).
pub fn chave(raiz: &Path) -> String {
    let s = raiz.to_string_lossy().replace('\\', "/");
    let s = s.trim_end_matches('/');
    let s = if s.is_empty() { "/" } else { s };
    if cfg!(windows) { s.to_lowercase() } else { s.to_string() }
}

/// Lê os registros (arquivo que não existe ou corrompido: nenhum).
pub fn ler_de(texto: &str) -> Vec<Registro> {
    serde_json::from_str::<Arquivo>(texto).map(|a| a.projetos).unwrap_or_default()
}

/// Põe (ou troca) o registro do projeto, como o mais recente, e deixa só os `MAX_PROJETOS` usados por último.
pub fn juntar(mut todos: Vec<Registro>, novo: Registro) -> Vec<Registro> {
    todos.retain(|r| r.raiz != novo.raiz);
    todos.push(novo);
    todos.sort_by_key(|r| std::cmp::Reverse(r.em));
    todos.truncate(MAX_PROJETOS);
    todos
}

pub fn escrever_em(todos: Vec<Registro>) -> String {
    serde_json::to_string_pretty(&Arquivo { versao: 1, projetos: todos }).unwrap_or_default()
}

impl super::grupos::NoGrupo for AbaGuardada {
    fn grupo(&self) -> usize {
        self.grupo
    }
    fn mudar_grupo(&mut self, g: usize) {
        self.grupo = g;
    }
}

/// Os agentes das abas de conversa guardadas, na ordem (a aba da versão anterior, sem agente, fica de fora).
pub fn agentes_guardados(r: &Registro) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for a in r.abas.iter().filter(|a| a.conversa) {
        if let Some(ag) = a.agente.as_deref().filter(|ag| !ag.is_empty())
            && !v.iter().any(|x| x == ag)
        {
            v.push(ag.to_string());
        }
    }
    v
}

/// Os terminais das abas de terminal guardadas, na ordem, e o que se guardou de cada um (das versões anteriores, só o
/// nome).
pub fn terminais_guardados(r: &Registro) -> Vec<(String, crate::painel::TerminalGuardado)> {
    let mut v: Vec<(String, crate::painel::TerminalGuardado)> = Vec::new();
    for a in &r.abas {
        if let Some(t) = a.terminal.as_deref().filter(|t| !t.is_empty())
            && !v.iter().any(|(x, _)| x == t)
        {
            let mut g = a.guardado.clone().unwrap_or_default();
            if g.nome.is_none() {
                g.nome = a.nome.clone();
            }
            v.push((t.to_string(), g));
        }
    }
    v
}

/// Tira as abas cujo arquivo sumiu (`existe` diz se ainda está lá) e as repetidas; o grupo que ficou sem abas por isso
/// fecha (o da direita passa para a esquerda), como quando se fecha a última aba dele. Arruma a ativa e o foco.
pub fn filtrar(mut r: Registro, existe: impl Fn(&AbaGuardada) -> bool) -> Registro {
    let grupos_antes = r.grupos.clamp(1, MAX_GRUPOS);
    let tinha: Vec<bool> = (0..grupos_antes).map(|g| r.abas.iter().any(|a| a.grupo == g)).collect();
    let mut vistos = std::collections::HashSet::new();
    // a mesma aba pode estar nos dois grupos (o mesmo arquivo dos dois lados), não duas vezes no mesmo
    r.abas.retain(|a| a.grupo < grupos_antes && vistos.insert((a.id(), a.grupo)) && existe(a));
    // os grupos que ficam: os que ainda têm abas e os que já eram vazios (o editor dividido à espera de um arquivo)
    let fica: Vec<bool> = (0..grupos_antes).map(|g| !tinha[g] || r.abas.iter().any(|a| a.grupo == g)).collect();
    let mut novo = vec![0usize; grupos_antes];
    let mut n = 0;
    for g in 0..grupos_antes {
        novo[g] = n;
        if fica[g] {
            n += 1;
        }
    }
    let grupos = n.max(1);
    for a in r.abas.iter_mut() {
        a.grupo = novo[a.grupo];
    }
    let mut ativas: Vec<Option<String>> = vec![None; grupos];
    for (g, id) in r.ativas.iter().enumerate().take(grupos_antes) {
        if fica[g] && novo[g] < grupos {
            ativas[novo[g]] = id.clone().filter(|id| r.abas.iter().any(|a| a.grupo == novo[g] && &a.id() == id));
        }
    }
    let foco = r.grupo_foco.min(grupos_antes - 1);
    r.grupo_foco = if fica[foco] { novo[foco] } else { novo[foco].min(grupos - 1) };
    r.grupos = grupos;
    r.ativas = ativas;
    r
}

/// O painel pelo nome guardado (o que não se conhece volta para Arquivos).
fn painel_de(nome: &str) -> Painel {
    match nome {
        "Alteracoes" => Painel::Alteracoes,
        "Historico" => Painel::Historico,
        "Tarefas" => Painel::Tarefas,
        _ => Painel::Arquivos,
    }
}

/// O estado da memória das abas de uma IDE.
pub struct Lembrar {
    arquivo: PathBuf,
    chave: String,
    /// As abas a reabrir no primeiro desenho (o editor precisa da janela); até lá nada é gravado.
    pendente: Option<Registro>,
    /// A rolagem guardada dos editores que ainda não foram desenhados (sem isso, voltaria a 0 na próxima gravação).
    rolagem: HashMap<String, f64>,
    /// O último registro gravado (só grava de novo se mudar).
    gravado: Option<Registro>,
}

impl Lembrar {
    /// Lê o registro do projeto (as abas ficam para o primeiro desenho).
    pub fn novo(raiz: &Path) -> Lembrar {
        Lembrar::em(nucleo::Config::padrao().dados.join(ARQUIVO), raiz)
    }

    /// O registro do projeto guardado em `arquivo` (os testes usam um à parte).
    pub(super) fn em(arquivo: PathBuf, raiz: &Path) -> Lembrar {
        let chave = chave(raiz);
        let texto = std::fs::read_to_string(&arquivo).unwrap_or_default();
        let r = ler_de(&texto).into_iter().find(|r| r.raiz == chave);
        // sem registro, um vazio: as abas com texto não salvo guardado voltam assim mesmo
        let pendente = Some(r.clone().unwrap_or_else(|| Registro { raiz: chave.clone(), grupos: 1, ..Default::default() }));
        Lembrar { arquivo, chave, pendente, rolagem: HashMap::new(), gravado: r }
    }

    /// A chave da sala (a pasta; `chave()`).
    pub fn chave(&self) -> &str {
        &self.chave
    }

    fn gravar(&mut self, r: Registro) {
        if self.gravado.as_ref().is_some_and(|g| g.igual(&r)) {
            return;
        }
        let todos = ler_de(&std::fs::read_to_string(&self.arquivo).unwrap_or_default());
        let texto = escrever_em(juntar(todos, r.clone()));
        if let Some(d) = self.arquivo.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let tmp = self.arquivo.with_extension("json.tmp");
        if std::fs::write(&tmp, texto).is_ok() && std::fs::rename(&tmp, &self.arquivo).is_ok() {
            self.gravado = Some(r);
        }
    }
}

impl Ide {
    /// As abas guardadas já voltaram (até o primeiro desenho, não)?
    pub(super) fn lembrar_pronto(&self) -> bool {
        self.lembrar.pendente.is_none()
    }

    /// Para os testes: as abas guardadas em `arquivo` voltam no próximo desenho, como ao abrir a sala.
    #[cfg(test)]
    pub fn lembrar_de_novo(&mut self, arquivo: PathBuf) {
        self.lembrar = Lembrar::em(arquivo, &self.raiz.clone());
    }

    /// Para os testes: a chave desta sala no arquivo (`chave()`).
    #[cfg(test)]
    pub fn chave_da_sala(&self) -> String {
        self.lembrar.chave().to_string()
    }

    /// A sessão do agente tem uma aba guardada nesta sala, que ainda vai voltar (antes do primeiro desenho)?
    pub fn guardada(&self, agente: &str) -> bool {
        self.lembrar.pendente.as_ref().is_some_and(|r| agentes_guardados(r).iter().any(|a| a == agente))
    }

    /// Ao abrir a sala: o painel e as pastas abertas voltam já (as abas, no primeiro desenho); daí em diante grava
    /// ~1 s depois de mudar, ao trocar de sala (a IDE sai) e ao fechar o app.
    pub(super) fn lembrar_inicio(&mut self, cx: &mut Context<Self>) {
        if let Some(r) = self.lembrar.pendente.clone() {
            self.painel = painel_de(&r.painel);
            if self.painel == Painel::Historico {
                self.carregar_historico(cx);
            }
            for p in &r.pastas {
                if super::resolver_dentro(&self.raiz, p).is_some_and(|x| x.is_dir()) && self.abertas.insert(p.clone()) {
                    self.carregar_pasta(p, cx);
                }
            }
        }
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(std::time::Duration::from_millis(1_000)).await;
            let r = this.update(cx, |ide: &mut Ide, cx| {
                ide.guardar_abas(cx);
                // o texto não salvo, ~1,5 s depois da última tecla (`nao_salvos.rs`)
                ide.guardar_nao_salvos(false, cx);
            });
            if r.is_err() {
                break;
            }
        })
        .detach();
        // ao trocar de sala (a IDE sai) e ao fechar o app, o texto não salvo também fica guardado
        cx.on_release(|ide: &mut Ide, cx| {
            ide.guardar_abas(cx);
            ide.guardar_nao_salvos(true, cx);
        })
        .detach();
        cx.on_app_quit(|ide: &mut Ide, cx| {
            ide.guardar_abas(cx);
            ide.guardar_nao_salvos(true, cx);
            async {}
        })
        .detach();
    }

    /// Reabre as abas guardadas (antes de desenhar: o editor precisa da janela).
    pub(super) fn lembrar_abas(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut r) = self.lembrar.pendente.take() else { return };
        let raiz = self.raiz.clone();
        // o texto não salvo guardado: a aba dele volta mesmo que não estivesse lembrada
        let guardados: HashMap<String, super::nao_salvos::Guardado> = self.guardados_da_sala().into_iter().map(|g| (g.caminho.clone(), g)).collect();
        let mut extras: Vec<&String> = guardados.keys().filter(|c| !r.abas.iter().any(|a| a.diff.is_none() && &a.caminho == *c)).collect();
        extras.sort();
        for c in extras {
            r.abas.push(AbaGuardada { caminho: c.clone(), grupo: r.grupo_foco.min(r.grupos.clamp(1, MAX_GRUPOS) - 1), ..Default::default() });
        }
        // as abas das sessões voltam onde estavam: a conversa pedida pela principal antes disto (abrir o agente) ou
        // uma nova (a principal cria; o agente que sumiu ou está no painel de baixo ou numa janela não volta, e o
        // grupo que só tinha ele fecha)
        let mut conversas: HashMap<String, gpui::Entity<crate::conversa::Conversa>> = HashMap::new();
        // as pedidas (abrir o agente, levar o terminal para o editor) ficam à frente no grupo delas
        let mut pedidas: Vec<String> = Vec::new();
        for ag in agentes_guardados(&r) {
            let id = super::id_da_conversa(&ag);
            let pedida = self.conversas_pendentes.iter().position(|(a, _, _)| *a == id).map(|i| self.conversas_pendentes.remove(i).1);
            if pedida.is_some() {
                pedidas.push(id.clone());
            }
            let c = pedida.or_else(|| self.nova_conversa.clone().and_then(|f| f(ag.clone(), cx)));
            if let Some(c) = c {
                conversas.insert(ag, c);
            }
        }
        // os terminais comuns voltam com o nome dado, a cor e o ícone (a principal cria a aba esperando pelo shell; sem
        // ele, um novo igual no lugar, se a preferência deixar); o que já está no painel de baixo não volta
        let mut terminais: HashMap<String, gpui::Entity<crate::conversa::Conversa>> = HashMap::new();
        for (t, g) in terminais_guardados(&r) {
            let id = super::id_do_terminal(&t);
            let pedida = self.conversas_pendentes.iter().position(|(a, _, _)| *a == id).map(|i| self.conversas_pendentes.remove(i).1);
            if pedida.is_some() {
                pedidas.push(id.clone());
            }
            let c = pedida.or_else(|| self.novo_terminal.clone().and_then(|f| f(t.clone(), g, cx)));
            if let Some(c) = c {
                terminais.insert(t, c);
            }
        }
        let r = filtrar(r, |a| match (&a.diff, super::resolver_aba(&raiz, &a.caminho)) {
            _ if a.git => true,
            _ if a.terminal.is_some() => a.terminal.as_ref().is_some_and(|t| terminais.contains_key(t)),
            _ if a.conversa => a.agente.as_ref().is_some_and(|ag| conversas.contains_key(ag)),
            // a aba "Comparar" (o disco x o não salvo) não volta (o grupo que só tinha ela fecha)
            (Some(r), _) if r == super::nao_salvos::COMPARAR => false,
            // com texto não salvo, volta até se o arquivo sumiu (salvar cria de novo)
            (None, _) if guardados.contains_key(&a.caminho) => true,
            (_, Some(p)) => p.is_file(),
            // o diff de um commit não precisa do arquivo no disco
            (Some(r), None) => !r.is_empty(),
            (None, None) => false,
        });
        let mut abas: Vec<Aba> = Vec::new();
        let mut diffs = Vec::new();
        let mut contadas = 0;
        for g in r.abas.iter() {
            // no máximo `MAX_ABAS`, fora as com texto não salvo (essas nunca ficam de fora)
            let guardado = if g.diff.is_none() { guardados.get(&g.caminho) } else { None };
            if guardado.is_none() {
                if contadas >= super::MAX_ABAS {
                    continue;
                }
                contadas += 1;
            }
            if g.git {
                let mut aba = Aba::vazia(g.id(), String::new());
                aba.vista = Vista::Git;
                aba.grupo = g.grupo;
                abas.push(aba);
                continue;
            }
            if let Some(t) = &g.terminal {
                if let Some(c) = terminais.remove(t) {
                    let mut aba = Aba::vazia(g.id(), String::new());
                    aba.vista = Vista::Conversa(c);
                    aba.grupo = g.grupo;
                    abas.push(aba);
                }
                continue;
            }
            if g.conversa {
                if let Some(c) = g.agente.as_ref().and_then(|ag| conversas.remove(ag)) {
                    let mut aba = Aba::vazia(g.id(), String::new());
                    aba.vista = Vista::Conversa(c);
                    aba.grupo = g.grupo;
                    abas.push(aba);
                }
                continue;
            }
            let mut aba = Aba::vazia(g.id(), g.caminho.clone());
            aba.grupo = g.grupo;
            aba.provisoria = g.provisoria;
            aba.previa = g.previa;
            match &g.diff {
                Some(rf) => {
                    aba.diff = Some(((!rf.is_empty()).then(|| rf.clone()), g.orig.clone()));
                    aba.vista = Vista::Aviso("…".into());
                    diffs.push(aba.id.clone());
                }
                None => {
                    aba.tamanho = super::resolver_aba(&raiz, &g.caminho).and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len()).unwrap_or(0);
                    // o mesmo arquivo já voltou no outro grupo: esta é a cópia dele (o texto acompanha; `espelho.rs`)
                    let gemea = abas.iter().position(|x| x.id == aba.id && x.diff.is_none());
                    let copia = gemea.and_then(|j| {
                        self.abas.push(std::mem::replace(&mut abas[j], Aba::vazia(String::new(), String::new())));
                        let n = self.abas.len() - 1;
                        let c = self.criar_gemea(n, g.grupo, window, cx);
                        let original = self.abas.pop();
                        if let Some(o) = original {
                            abas[j] = o;
                        }
                        c
                    });
                    match copia {
                        Some(c) => aba = Aba { provisoria: g.provisoria, ..c },
                        None => {
                            self.encher_arquivo(&mut aba, window, cx);
                            if let Some(gd) = guardado {
                                self.recuperar_nao_salvo(&mut aba, gd, window, cx);
                            }
                        }
                    }
                    if let Vista::Editor(ed) = &aba.vista {
                        ed.update(cx, |e, cx| {
                            if let Some((l, c)) = g.cursor {
                                // sem pôr o foco (o editor ainda não está na tela)
                                let off = e.text().position_to_offset(&Position::new(l, c));
                                e.set_selected_range(off..off, cx);
                            }
                            if let Some(y) = g.rolagem {
                                e.set_scroll_y_f64(y, cx);
                            }
                        });
                        if let Some(y) = g.rolagem {
                            self.lembrar.rolagem.insert(aba.id.clone(), y);
                        }
                    }
                }
            }
            abas.push(aba);
        }
        // o que já estava aberto (não deve haver: o arquivo pedido abre depois) fica depois das guardadas
        for mut a in std::mem::take(&mut self.abas) {
            if !abas.iter().any(|x| x.id == a.id) {
                a.grupo = a.grupo.min(r.grupos - 1);
                abas.push(a);
            }
        }
        self.abas = abas;
        self.grupos = r.grupos.clamp(1, MAX_GRUPOS);
        self.ativas = Default::default();
        for (g, id) in r.ativas.iter().enumerate().take(MAX_GRUPOS) {
            self.ativas[g] = id.clone();
        }
        self.grupo_foco = r.grupo_foco.min(self.grupos - 1);
        self.proporcao = super::grupos::proporcao_valida(r.proporcao);
        for id in pedidas {
            if let Some(i) = self.abas.iter().position(|a| a.eh_conversa() && a.id == id) {
                self.ativar_aba(i, cx);
            }
        }
        for id in diffs {
            if let Some(i) = self.abas.iter().position(|a| a.id == id) {
                self.preencher_diff(i, cx);
            }
        }
        cx.notify();
    }

    /// Para os testes: o que a aba do terminal `pty` guarda com a sala (a pasta, o shell, o nome, a cor e o ícone).
    #[cfg(test)]
    pub fn guardado_do_terminal(&self, pty: &str, cx: &App) -> Option<crate::painel::TerminalGuardado> {
        self.registro(cx)?.abas.into_iter().find(|a| a.terminal.as_deref() == Some(pty))?.guardado
    }

    /// O estado de agora, para guardar (None: as guardadas ainda não foram reabertas).
    fn registro(&self, cx: &App) -> Option<Registro> {
        if self.lembrar.pendente.is_some() {
            return None;
        }
        let abas = self
            .abas
            .iter()
            .filter(|a| match (&a.vista, a.terminal()) {
                // o terminal novo que ainda não abriu (o id provisório) não tem o que guardar
                (Vista::Conversa(c), Some(_)) => c.read(cx).terminal_do_editor().is_some(),
                // a aba GitHub e os logs não voltam (nada do gh é guardado)
                (Vista::GitHub(_), _) => false,
                _ => true,
            })
            .map(|a| {
                if matches!(a.vista, Vista::Git) {
                    return AbaGuardada { grupo: a.grupo, git: true, ..Default::default() };
                }
                if let Some(ag) = a.agente() {
                    return AbaGuardada { grupo: a.grupo, conversa: true, agente: Some(ag.to_string()), ..Default::default() };
                }
                if let (Some(t), Vista::Conversa(c)) = (a.terminal(), &a.vista) {
                    let c = c.read(cx);
                    // o nome também fora do guardado: uma versão anterior lê só ele
                    return AbaGuardada { grupo: a.grupo, terminal: Some(t.to_string()), nome: c.nome_dado(t), guardado: Some(c.guardado_de(t, cx)), ..Default::default() };
                }
                let (diff, orig) = match &a.diff {
                    Some((r, o)) => (Some(r.clone().unwrap_or_default()), o.clone()),
                    None => (None, None),
                };
                let (cursor, rolagem) = match &a.vista {
                    Vista::Editor(ed) => {
                        let e = ed.read(cx);
                        let p = e.cursor_position();
                        // o editor que ainda não foi desenhado fica com a rolagem guardada
                        let rolagem = if e.visible_row_range().is_some() { Some(e.scroll_y_f64()) } else { self.lembrar.rolagem.get(&a.id).copied() };
                        (Some((p.line, p.character)), rolagem.filter(|y| *y < 0.))
                    }
                    _ => (None, None),
                };
                AbaGuardada { caminho: a.caminho.clone(), diff, orig, grupo: a.grupo, provisoria: a.provisoria, previa: a.previa, cursor, rolagem, ..Default::default() }
            })
            .collect();
        let mut pastas: Vec<String> = self.abertas.iter().cloned().collect();
        pastas.sort();
        pastas.truncate(MAX_PASTAS);
        Some(Registro {
            raiz: self.lembrar.chave.clone(),
            em: crate::escritorio::agora_ms(),
            abas,
            ativas: self.ativas[..self.grupos].to_vec(),
            grupos: self.grupos,
            grupo_foco: self.grupo_foco,
            painel: format!("{:?}", self.painel),
            pastas,
            // metade a metade não precisa ser escrito
            proporcao: (self.proporcao != super::grupos::PROPORCAO_PADRAO).then_some(self.proporcao),
        })
    }

    /// Grava o estado das abas, se mudou desde a última vez.
    pub fn guardar_abas(&mut self, cx: &App) {
        if let Some(r) = self.registro(cx) {
            self.lembrar.gravar(r);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn aba(c: &str, g: usize) -> AbaGuardada {
        AbaGuardada { caminho: c.into(), grupo: g, ..Default::default() }
    }

    fn reg(raiz: &str, em: i64) -> Registro {
        Registro { raiz: raiz.into(), em, grupos: 1, ..Default::default() }
    }

    #[test]
    fn ida_e_volta() {
        let mut r = reg("/home/eu/proj", 5);
        r.abas = vec![
            AbaGuardada { cursor: Some((10, 4)), rolagem: Some(-320.5), ..aba("src/a.rs", 0) },
            AbaGuardada { diff: Some(String::new()), provisoria: true, ..aba("b.rs", 1) },
            AbaGuardada { diff: Some("abc123".into()), orig: Some("velho.rs".into()), ..aba("novo.rs", 1) },
            AbaGuardada { previa: true, ..aba("LEIA.md", 0) },
        ];
        r.grupos = 2;
        r.ativas = vec![Some("arquivo:src/a.rs".into()), Some("diff::b.rs".into())];
        r.grupo_foco = 1;
        r.painel = "Alteracoes".into();
        r.pastas = vec!["src".into()];
        r.proporcao = Some(0.35);
        let texto = escrever_em(vec![r.clone()]);
        assert_eq!(ler_de(&texto), vec![r.clone()]);
        assert_eq!(r.abas[1].id(), "diff::b.rs");
        assert_eq!(r.abas[2].id(), "diff:abc123:novo.rs");
        assert_eq!(painel_de(&r.painel), Painel::Alteracoes);
        assert_eq!(painel_de("Busca que ainda não existe"), Painel::Arquivos);
    }

    #[test]
    fn arquivo_corrompido_ou_antigo_nao_quebra() {
        assert!(ler_de("").is_empty());
        assert!(ler_de("{ isto não é json").is_empty());
        assert!(ler_de("[1, 2, 3]").is_empty());
        // campos que faltam ficam com o padrão; os que sobram são ignorados
        let r = ler_de(r#"{"projetos":[{"raiz":"/x","abas":[{"caminho":"a.rs","futuro":1}]}]}"#);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].abas[0].caminho, "a.rs");
        assert_eq!(r[0].abas[0].cursor, None);
    }

    #[test]
    fn guarda_so_os_mais_recentes() {
        let mut todos = Vec::new();
        for i in 0..(MAX_PROJETOS as i64 + 5) {
            todos = juntar(todos, reg(&format!("/p{i}"), i));
        }
        assert_eq!(todos.len(), MAX_PROJETOS);
        assert_eq!(todos[0].raiz, format!("/p{}", MAX_PROJETOS + 4));
        assert!(!todos.iter().any(|r| r.raiz == "/p0"));
        // usar de novo um projeto o traz para o começo, sem repetir
        let todos = juntar(todos, reg("/p10", 1_000));
        assert_eq!(todos[0].raiz, "/p10");
        assert_eq!(todos.iter().filter(|r| r.raiz == "/p10").count(), 1);
    }

    #[test]
    fn pula_os_que_sumiram() {
        let mut r = reg("/x", 1);
        r.abas = vec![aba("a.rs", 0), aba("sumiu.rs", 0), aba("a.rs", 0), aba("c.rs", 0)];
        r.ativas = vec![Some("arquivo:sumiu.rs".into())];
        let r = filtrar(r, |a| a.caminho != "sumiu.rs");
        let nomes: Vec<&str> = r.abas.iter().map(|a| a.caminho.as_str()).collect();
        assert_eq!(nomes, vec!["a.rs", "c.rs"]);
        // a ativa sumiu: a IDE mostra a primeira do grupo
        assert_eq!(r.ativas, vec![None]);
    }

    #[test]
    fn grupo_que_ficou_vazio_fecha() {
        // todas as do grupo da esquerda sumiram: o da direita passa a ser o único
        let mut r = reg("/x", 1);
        r.abas = vec![aba("sumiu.rs", 0), aba("b.rs", 1), aba("c.rs", 1)];
        r.grupos = 2;
        r.ativas = vec![Some("arquivo:sumiu.rs".into()), Some("arquivo:c.rs".into())];
        r.grupo_foco = 1;
        let r = filtrar(r, |a| a.caminho != "sumiu.rs");
        assert_eq!(r.grupos, 1);
        assert!(r.abas.iter().all(|a| a.grupo == 0));
        assert_eq!(r.ativas, vec![Some("arquivo:c.rs".into())]);
        assert_eq!(r.grupo_foco, 0);
        // as do grupo da direita sumiram
        let mut r = reg("/x", 1);
        r.abas = vec![aba("a.rs", 0), aba("sumiu.rs", 1)];
        r.grupos = 2;
        r.ativas = vec![Some("arquivo:a.rs".into()), Some("arquivo:sumiu.rs".into())];
        r.grupo_foco = 1;
        let r = filtrar(r, |a| a.caminho != "sumiu.rs");
        assert_eq!((r.grupos, r.grupo_foco), (1, 0));
        assert_eq!(r.ativas, vec![Some("arquivo:a.rs".into())]);
    }

    #[test]
    fn grupo_vazio_de_proposito_fica() {
        // dividido sem nada à direita ainda (à espera de um arquivo): continua dividido
        let mut r = reg("/x", 1);
        r.abas = vec![aba("a.rs", 0)];
        r.grupos = 2;
        r.ativas = vec![Some("arquivo:a.rs".into()), None];
        r.grupo_foco = 1;
        let r = filtrar(r, |_| true);
        assert_eq!((r.grupos, r.grupo_foco), (2, 1));
        // número de grupos impossível ou aba num grupo que não existe
        let mut r = reg("/x", 1);
        r.abas = vec![aba("a.rs", 0), aba("b.rs", 7)];
        r.grupos = 9;
        r.grupo_foco = 5;
        let r = filtrar(r, |_| true);
        assert_eq!(r.grupos, 2);
        assert_eq!(r.abas.len(), 1);
        assert!(r.grupo_foco < r.grupos);
    }

    #[test]
    fn abas_das_sessoes_guardam_o_agente_e_o_lugar() {
        let conversa = |ag: &str, g| AbaGuardada { grupo: g, conversa: true, agente: Some(ag.into()), ..Default::default() };
        // duas sessões: uma depois de um arquivo, outra sozinha no grupo da direita
        let mut r = reg("/x", 1);
        r.abas = vec![aba("a.rs", 0), conversa("ag1", 0), conversa("ag2", 1)];
        r.grupos = 2;
        r.ativas = vec![Some("conversa:ag1".into()), Some("conversa:ag2".into())];
        // vai e volta do arquivo sem caminho (e sem as chaves nas abas comuns)
        let texto = escrever_em(vec![r.clone()]);
        assert_eq!(texto.matches("\"conversa\": true").count(), 2);
        assert_eq!(texto.matches("\"agente\"").count(), 2);
        assert_eq!(ler_de(&texto), vec![r.clone()]);
        assert_eq!(r.abas[1].id(), "conversa:ag1");
        assert_eq!(agentes_guardados(&r), vec!["ag1".to_string(), "ag2".to_string()]);
        // as duas voltam (as ativas também)
        let todas = filtrar(r.clone(), |_| true);
        assert_eq!((todas.abas.len(), todas.grupos), (3, 2));
        assert_eq!(todas.ativas[1].as_deref(), Some("conversa:ag2"));
        // a ag2 foi para o painel de baixo: não volta, e o grupo que só tinha ela fecha
        let sem = filtrar(r.clone(), |a| a.agente.as_deref() != Some("ag2"));
        assert_eq!((sem.abas.len(), sem.grupos), (2, 1));
        assert_eq!(sem.ativas, vec![Some("conversa:ag1".into())]);
    }

    #[test]
    fn abas_dos_terminais_guardam_a_pasta_o_shell_a_cor_e_o_icone() {
        use crate::painel::{CorTerminal, IconeTerminal, TerminalGuardado};
        let g = TerminalGuardado {
            cwd: "/projeto".into(),
            conta: Some("acc".into()),
            nome: Some("servidor".into()),
            shell: Some(("/bin/bash".into(), vec!["-l".into()])),
            cor: Some(CorTerminal::Ciano),
            icone: Some(IconeTerminal::Globo),
        };
        let mut r = reg("/x", 1);
        r.abas = vec![AbaGuardada { terminal: Some("p1".into()), nome: g.nome.clone(), guardado: Some(g.clone()), ..Default::default() }];
        let texto = escrever_em(vec![r.clone()]);
        assert!(texto.contains("\"cor\": \"ciano\"") && texto.contains("\"icone\": \"globo\""), "{texto}");
        assert_eq!(ler_de(&texto), vec![r.clone()]);
        assert_eq!(terminais_guardados(&r), vec![("p1".to_string(), g.clone())]);
        // o registro de uma versão anterior (só o nome): volta com o nome, sem a pasta (a do projeto, ao restaurar)
        let antigo = r#"{"versao":1,"projetos":[{"raiz":"/x","em":1,"grupos":1,"abas":[{"caminho":"","grupo":0,"terminal":"p1","nome":"servidor"}]}]}"#;
        let lido = ler_de(antigo);
        assert_eq!(terminais_guardados(&lido[0]), vec![("p1".to_string(), TerminalGuardado { nome: Some("servidor".into()), ..Default::default() })]);
        // um guardado estragado (ou de uma versão que ainda não existe) não apaga a aba: fica o nome
        let estranho = antigo.replace(r#""nome":"servidor"}"#, r#""nome":"servidor","guardado":{"cwd":7,"cor":"furta-cor"}}"#);
        let lido = ler_de(&estranho);
        assert_eq!(lido[0].abas.len(), 1);
        assert_eq!(terminais_guardados(&lido[0])[0].1.nome.as_deref(), Some("servidor"));
    }

    #[test]
    fn abas_dos_terminais_guardam_o_pty_o_nome_e_o_lugar() {
        let terminal = |t: &str, nome: Option<&str>, g| AbaGuardada { grupo: g, terminal: Some(t.into()), nome: nome.map(String::from), ..Default::default() };
        let mut r = reg("/x", 1);
        r.abas = vec![aba("a.rs", 0), terminal("p1", Some("servidor"), 0), terminal("p2", None, 1)];
        r.grupos = 2;
        r.ativas = vec![Some("shell:p1".into()), Some("shell:p2".into())];
        // vai e volta do arquivo (sem as chaves nas abas comuns)
        let texto = escrever_em(vec![r.clone()]);
        assert_eq!(texto.matches("\"terminal\"").count(), 2);
        assert_eq!(texto.matches("\"nome\"").count(), 1);
        assert!(!texto.contains("\"conversa\""));
        assert_eq!(ler_de(&texto), vec![r.clone()]);
        assert_eq!(r.abas[1].id(), "shell:p1");
        let nomes: Vec<(String, Option<String>)> = terminais_guardados(&r).into_iter().map(|(t, g)| (t, g.nome)).collect();
        assert_eq!(nomes, vec![("p1".to_string(), Some("servidor".to_string())), ("p2".to_string(), None)]);
        // nenhum agente aqui
        assert!(agentes_guardados(&r).is_empty());
        // o p2 não existe mais (o shell fechou com o app fechado): não volta, e o grupo que só tinha ele fecha
        let sem = filtrar(r.clone(), |a| a.terminal.as_deref() != Some("p2"));
        assert_eq!((sem.abas.len(), sem.grupos), (2, 1));
        assert_eq!(sem.ativas, vec![Some("shell:p1".into())]);
    }

    #[test]
    fn aba_da_conversa_da_versao_anterior_sai_sem_erro() {
        // a versão anterior guardava uma aba só, sem o agente: ela sai (o grupo que só tinha ela fecha)
        let texto = r#"{"versao":1,"projetos":[{"raiz":"/x","em":1,"abas":[{"caminho":"a.rs","grupo":0},{"caminho":"","grupo":1,"conversa":true}],"ativas":["arquivo:a.rs","conversa"],"grupos":2,"grupo_foco":1}]}"#;
        let r = ler_de(texto);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].abas[1].id(), "conversa:");
        assert!(agentes_guardados(&r[0]).is_empty());
        let r = filtrar(r[0].clone(), |a| !a.conversa || a.agente.is_some());
        assert_eq!((r.abas.len(), r.grupos, r.grupo_foco), (1, 1, 0));
        assert_eq!(r.ativas, vec![Some("arquivo:a.rs".into())]);
    }

    #[test]
    fn chave_da_pasta() {
        assert_eq!(chave(Path::new("/home/eu/proj/")), "/home/eu/proj");
        assert_eq!(chave(Path::new("/")), "/");
        if cfg!(windows) {
            assert_eq!(chave(Path::new(r"C:\Users\Eu\Proj")), "c:/users/eu/proj");
        }
    }

    #[test]
    fn so_grava_quando_muda() {
        let dir = std::env::temp_dir().join(format!("escritorio-rs-lembrar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut l = Lembrar { arquivo: dir.join(ARQUIVO), chave: "/x".into(), pendente: None, rolagem: HashMap::new(), gravado: None };
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(ARQUIVO), "lixo corrompido").unwrap();
        let mut r = reg("/x", 1);
        r.abas = vec![aba("a.rs", 0)];
        l.gravar(r.clone());
        let lido = ler_de(&std::fs::read_to_string(dir.join(ARQUIVO)).unwrap());
        assert_eq!(lido, vec![r.clone()]);
        assert!(!dir.join("ide-abas.json.tmp").exists());
        // o mesmo estado (outra hora) não grava de novo
        std::fs::write(dir.join(ARQUIVO), "").unwrap();
        l.gravar(Registro { em: 99, ..r });
        assert_eq!(std::fs::read_to_string(dir.join(ARQUIVO)).unwrap(), "");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
