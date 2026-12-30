//! A conversa nativa na interface (port de `client/src/ui/nativo.ts`, `nativo-modelo.ts`, `rajada.ts` e do cartão de
//! permissão de `permission.ts`): rótulos dos modos, o nome do modelo, o contexto, a rajada do ditado e o cartão do
//! pedido (aprovar, sempre permitir, recusar, perguntas e plano). E a lógica da barra embaixo da caixa, no visual da
//! extensão do Claude Code para o VS Code (`conversa/barra_caixa.rs` desenha): o modo curto com o ícone, o modelo usado
//! de verdade e o esforço, a cor do anel do contexto, o relógio do cache do prompt, os subagentes rodando, o botão de
//! enviar ou parar, o texto da caixa vazia e o quanto a barra aperta quando a caixa fica estreita.

use crate::conversa::CoresTerm;
use crate::markdown;
use crate::tema::Tema;
use gpui::prelude::FluentBuilder;
use gpui::{div, px, svg, AnyElement, App, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nucleo::tipos::{AgentInfo, AgentKind, AgentStatus, Ms, NativoCache, NativoEstado, NativoModelo, PermissionRequestInfo, ShellJob};
use std::rc::Rc;

/// Ordem do Shift+Tab (como no Claude Code): o `bypassPermissions` fica de fora (só pedindo no menu, onde nem está).
pub const CICLO_MODOS: [&str; 4] = ["default", "acceptEdits", "plan", "auto"];

pub fn rotulo_modo(m: &str) -> String {
    match m {
        "default" => tr!("Pedir permissão"),
        "acceptEdits" => tr!("Aceitar edições"),
        "plan" => tr!("Planejar"),
        "auto" => tr!("Automático"),
        "dontAsk" => tr!("Não perguntar"),
        "bypassPermissions" => tr!("Sem permissões"),
        outro => return outro.to_string(),
    }
    .to_string()
}

pub fn dica_modo(m: &str) -> &'static str {
    match m {
        "default" => tr!("Pergunta antes de editar arquivos e rodar comandos"),
        "acceptEdits" => tr!("Edita arquivos sem perguntar; comandos ainda pedem permissão"),
        "plan" => tr!("Só lê e planeja; mostra o plano para você aprovar antes de mexer em algo"),
        "auto" => tr!("Decide sozinho o que precisa de permissão"),
        "dontAsk" => tr!("Recusa sozinho o que pediria permissão"),
        "bypassPermissions" => tr!("Faz tudo sem perguntar"),
        _ => "",
    }
}

pub fn proximo_modo(atual: &str) -> &'static str {
    let i = CICLO_MODOS.iter().position(|m| *m == atual);
    CICLO_MODOS[i.map(|i| (i + 1) % CICLO_MODOS.len()).unwrap_or(0)]
}

pub fn modos_do_menu(atual: &str) -> Vec<String> {
    let mut base: Vec<String> = CICLO_MODOS.iter().map(|s| s.to_string()).collect();
    let conhecido = ["default", "acceptEdits", "plan", "auto", "dontAsk", "bypassPermissions"].contains(&atual);
    if !base.iter().any(|m| m == atual) && conhecido {
        base.push(atual.to_string());
    }
    base
}

/// "claude-opus-5-5" → "Opus 5.5"; com a lista da sessão, o nome que ela dá ao valor escolhido.
pub fn nome_do_modelo(modelo: Option<&str>, modelos: &[NativoModelo]) -> String {
    let Some(m) = modelo else { return tr!("Modelo").into() };
    if let Some(igual) = modelos.iter().find(|x| x.value == m && x.value != "default") {
        return regex::Regex::new(r"\s*\(.*\)$").expect("regex fixa").replace(&igual.display_name, "").into_owned();
    }
    let re = regex::Regex::new(r"(?i)^claude-([a-z]+)-(\d+)(?:-(\d+))?(?:-\d{8})?(\[1m\])?$").expect("regex fixa");
    if let Some(c) = re.captures(m) {
        let fam = &c[1];
        let mut s = format!("{}{} {}", fam[..1].to_uppercase(), &fam[1..], &c[2]);
        if let Some(x) = c.get(3) {
            s.push('.');
            s.push_str(x.as_str());
        }
        if c.get(4).is_some() {
            s.push_str(" 1M");
        }
        return s;
    }
    m.to_string()
}

pub fn porcentagem_contexto(usados: Option<u64>, janela: Option<u64>) -> Option<u32> {
    let j = janela.filter(|j| *j > 0)?;
    Some(((usados.unwrap_or(0) as f64 / j as f64) * 100.0).round().clamp(0.0, 100.0) as u32)
}

// ---------------------------------------------------------------- a barra da caixa (como a da extensão)

/// O nome curto do modo no botão da direita (o "⚡ Auto" da extensão).
pub fn rotulo_curto_modo(m: &str) -> String {
    if m == "auto" {
        return tr!("Auto").into();
    }
    rotulo_modo(m)
}

/// O ícone do modo (Lucide, `icons/<nome>.svg`).
pub fn icone_modo(m: &str) -> &'static str {
    match m {
        "auto" => "zap",
        "acceptEdits" => "file-pen",
        "plan" => "list-checks",
        "dontAsk" => "ban",
        "bypassPermissions" => "shield-off",
        _ => "hand",
    }
}

/// O esforço como a extensão mostra ao lado do modelo ("Opus 5.5 High").
pub fn rotulo_esforco(e: &str) -> String {
    match e {
        "low" => tr!("Baixo"),
        "medium" => tr!("Médio"),
        "high" => tr!("Alto"),
        "xhigh" => tr!("Extra alto"),
        "max" => tr!("Máximo"),
        outro => return outro.to_string(),
    }
    .to_string()
}

/// O modelo escolhido, na lista da sessão: pelo valor ("opus") ou pelo id que ele escolhe (o `system/init` traz o id).
/// Sem nada escolhido, o padrão.
pub fn modelo_escolhido(est: &NativoEstado) -> Option<&NativoModelo> {
    let lista = &est.modelos;
    match est.modelo.as_deref() {
        Some(m) => lista.iter().find(|x| x.value == m).or_else(|| lista.iter().find(|x| x.resolved_model.as_deref() == Some(m))),
        None => lista.iter().find(|x| x.value == "default"),
    }
}

/// Os níveis de esforço do modelo em uso (vazio: o modelo não tem esforço, e o seletor não mostra a linha).
pub fn niveis_esforco(est: &NativoEstado) -> Vec<String> {
    let servido = || est.modelo_servido.as_deref().and_then(|s| est.modelos.iter().find(|x| x.resolved_model.as_deref() == Some(s)));
    modelo_escolhido(est).or_else(servido).map(|m| m.esforcos.clone()).unwrap_or_default()
}

/// "claude-opus-5-5-20261001" → "Opus 5.5" (sem a data).
fn nome_curto(id: &str) -> String {
    let sem_data = regex::Regex::new(r"-\d{8}(\[1m\])?$").expect("regex fixa").replace(id, "$1").into_owned();
    nome_do_modelo(Some(&sem_data), &[])
}

/// O nome do chip do modelo: o que respondeu por último (o usado de verdade); antes da primeira resposta, ou logo
/// depois de trocar, o escolhido na lista (pelo id que ele escolhe).
pub fn rotulo_modelo(est: &NativoEstado) -> String {
    if let Some(s) = est.modelo_servido.as_deref() {
        return nome_curto(s);
    }
    if let Some(m) = modelo_escolhido(est) {
        if let Some(r) = m.resolved_model.as_deref().filter(|r| !r.is_empty()) {
            return nome_curto(r);
        }
        if m.value != "default" {
            return nome_do_modelo(Some(&m.value), &est.modelos);
        }
    }
    match est.modelo.as_deref() {
        Some(m) if m != "default" => nome_curto(m),
        _ => tr!("Modelo").into(),
    }
}

/// O esforço ao lado do modelo, quando o modelo tem esforço e o Claude Code disse qual.
pub fn esforco_do_chip(est: &NativoEstado) -> Option<String> {
    let e = est.esforco.as_deref()?;
    niveis_esforco(est).iter().any(|n| n == e).then(|| rotulo_esforco(e))
}

/// A cor do anel do contexto conforme enche: folgado, enchendo (amarelo) e quase cheio (vermelho).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NivelContexto {
    Folgado,
    Enchendo,
    Cheio,
}

pub fn nivel_contexto(p: u32) -> NivelContexto {
    match p {
        0..60 => NivelContexto::Folgado,
        60..85 => NivelContexto::Enchendo,
        _ => NivelContexto::Cheio,
    }
}

/// A dica do anel: o quanto foi usado e o quanto falta até ele compactar sozinho.
pub fn dica_contexto(p: u32) -> String {
    trf!("{p}% do contexto usado · {r}% livre até compactar sozinho", p, r = 100 - p.min(100))
}

/// O cache do prompt agora (como o relógio da extensão): quente com os minutos que faltam, frio (expirou ou a conversa
/// foi compactada) ou desconhecido (sem resposta ainda nesta sessão).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JanelaCache {
    Desconhecida,
    Quente { minutos: i64 },
    Fria { compactado: bool, parado_ms: i64, tokens: Option<u64> },
}

pub fn janela_cache(c: Option<&NativoCache>, agora: Ms) -> JanelaCache {
    let Some(c) = c else { return JanelaCache::Desconhecida };
    if let Some(em) = c.compactado_em {
        return JanelaCache::Fria { compactado: true, parado_ms: (agora - em).max(0), tokens: None };
    }
    let (Some(ancora), Some(ttl)) = (c.ancora, c.ttl_ms) else { return JanelaCache::Desconhecida };
    let falta = ttl.min(ancora + ttl - agora);
    if falta > 0 {
        return JanelaCache::Quente { minutos: (falta + 59_999) / 60_000 };
    }
    JanelaCache::Fria { compactado: false, parado_ms: agora - ancora, tokens: c.tokens }
}

/// O texto do relógio: "59m" com o cache quente; frio ou desconhecido, nada (o frio mostra só o ícone apagado).
pub fn rotulo_cache(j: &JanelaCache) -> Option<String> {
    match j {
        JanelaCache::Quente { minutos } => Some(format!("{minutos}m")),
        _ => None,
    }
}

/// "45m", "2h 5m", "1d 3h".
fn duracao_curta(ms: i64) -> String {
    let min = (ms / 60_000).max(0);
    if min < 60 {
        return format!("{min}m");
    }
    let h = min / 60;
    if h < 24 {
        return format!("{h}h {}m", min % 60);
    }
    format!("{}d {}h", h / 24, h % 24)
}

/// "12k", "1.2M".
fn tokens_curtos(n: u64) -> String {
    if n >= 1_000_000 {
        traducao::decimal(format!("{:.1}M", n as f64 / 1e6))
    } else if n >= 1_000 {
        format!("{}k", (n as f64 / 1000.0).round() as u64)
    } else {
        n.to_string()
    }
}

/// A dica do relógio.
pub fn dica_cache(j: &JanelaCache) -> String {
    match j {
        JanelaCache::Desconhecida => String::new(),
        JanelaCache::Quente { minutos } => trf!("Cache do prompt ativo: faltam uns {minutos} min. Mandar antes disso é mais rápido e gasta menos.", minutos),
        JanelaCache::Fria { compactado: true, .. } => tr!("O cache do prompt não cobre a conversa compactada: a próxima mensagem põe a conversa no cache de novo.").into(),
        JanelaCache::Fria { parado_ms, tokens, .. } => {
            let tempo = duracao_curta(*parado_ms);
            match tokens {
                Some(n) => trf!("O cache do prompt deve ter expirado (parado há {tempo}): a próxima mensagem põe de novo no cache uns {n} tokens, mais devagar e gastando mais.", tempo, n = tokens_curtos(*n)),
                None => trf!("O cache do prompt deve ter expirado (parado há {tempo}): a próxima mensagem põe a conversa no cache de novo, mais devagar e gastando mais.", tempo),
            }
        }
    }
}

/// Os subagentes do agente rodando agora (trabalhando ou esperando você), na ordem em que começaram.
pub fn agentes_rodando<'a>(agente: &str, agentes: &'a [AgentInfo]) -> Vec<&'a AgentInfo> {
    let mut v: Vec<&AgentInfo> = agentes
        .iter()
        .filter(|a| a.kind == AgentKind::Sub && a.parent_id.as_deref() == Some(agente) && matches!(a.status, AgentStatus::Working | AgentStatus::Waiting | AgentStatus::Shell))
        .collect();
    v.sort_by_key(|a| a.started_at);
    v
}

/// As tarefas em segundo plano do agente e dos subagentes dele (Bash com `run_in_background` ou mandado para o fundo, e
/// Monitor), rodando com ele trabalhando ou parado, na ordem em que começaram: as "background tasks" da extensão do VS
/// Code. Um job visto em dois agentes conta uma vez.
pub fn tarefas_rodando(agente: &str, agentes: &[AgentInfo]) -> Vec<ShellJob> {
    let mut ids = vec![agente.to_string()];
    let mut i = 0;
    while i < ids.len() {
        let pai = ids[i].clone();
        for a in agentes {
            if a.parent_id.as_deref() == Some(pai.as_str()) && !ids.contains(&a.id) {
                ids.push(a.id.clone());
            }
        }
        i += 1;
    }
    let mut vistos = std::collections::HashSet::new();
    let mut v: Vec<ShellJob> = ids
        .iter()
        .filter_map(|id| agentes.iter().find(|a| &a.id == id))
        .flat_map(|a| a.shells.iter().filter(|j| j.background).cloned())
        .filter(|j| vistos.insert(j.id.clone()))
        .collect();
    v.sort_by(|a, b| a.started_at.cmp(&b.started_at).then_with(|| a.id.cmp(&b.id)));
    v
}

/// O chip das tarefas: "● 2 tarefas", ao lado do dos agentes.
pub fn rotulo_tarefas(n: usize) -> String {
    trn!(n, "{n} tarefa", "{n} tarefas")
}

/// Há quanto tempo a tarefa roda: "40s", "3m", "1h05".
pub fn tempo_da_tarefa(ms: i64) -> String {
    if ms < 60_000 {
        format!("{}s", (ms / 1000).max(0))
    } else {
        duracao_curta(ms)
    }
}

/// O fim da saída de uma tarefa em segundo plano (o arquivo `.output` que o Claude Code grava): as últimas `linhas`
/// linhas, sem as cores do terminal e só com o último estado de uma linha redesenhada (`\r`). Lê só os últimos 32 KB.
/// None se não é um `.output` ou não dá para ler; vazio se ainda não saiu nada.
pub fn fim_da_saida(caminho: &str, linhas: usize) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    if !caminho.ends_with(".output") {
        return None;
    }
    let mut f = std::fs::File::open(caminho).ok()?;
    let tamanho = f.metadata().ok()?.len();
    let ini = tamanho.saturating_sub(32 * 1024);
    f.seek(SeekFrom::Start(ini)).ok()?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).ok()?;
    let texto = String::from_utf8_lossy(&bytes);
    let cores = regex::Regex::new(r"\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)?").expect("regex fixa");
    let texto = cores.replace_all(&texto, "");
    let mut todas: Vec<&str> = texto.lines().map(|l| l.trim_end_matches('\r').rsplit('\r').next().unwrap_or("")).collect();
    // começou no meio de uma linha: ela sai
    if ini > 0 && !todas.is_empty() {
        todas.remove(0);
    }
    while todas.last().is_some_and(|l| l.trim().is_empty()) {
        todas.pop();
    }
    let de = todas.len().saturating_sub(linhas);
    Some(todas[de..].join("\n"))
}

/// O chip dos agentes: "● 2 agentes"; o ponto fica amarelo com algum esperando você.
pub fn rotulo_agentes(n: usize) -> String {
    trn!(n, "{n} agente", "{n} agentes")
}

/// O botão de enviar: desligado sem texto, enviar, pôr na fila (com ele trabalhando) ou parar (trabalhando, sem
/// texto), como a extensão.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotaoEnviar {
    Desligado,
    Enviar,
    NaFila,
    Parar,
}

pub fn botao_enviar(tem_texto: bool, ocupado: bool, fim: bool) -> BotaoEnviar {
    match (fim, ocupado, tem_texto) {
        (true, _, _) => BotaoEnviar::Desligado,
        (false, true, false) => BotaoEnviar::Parar,
        (false, true, true) => BotaoEnviar::NaFila,
        (false, false, true) => BotaoEnviar::Enviar,
        (false, false, false) => BotaoEnviar::Desligado,
    }
}

/// A cor do Claude (o laranja terracota do botão de enviar da extensão) e a mesma um pouco mais clara (o hover).
pub const COR_CLAUDE: u32 = 0xD97757;
pub const COR_CLAUDE_CLARA: u32 = 0xE38A6D;

/// As cores do botão de enviar (fundo, fundo com o mouse em cima, a seta ou o quadrado): a cor do Claude com a seta
/// branca; desligado, a mesma cor apagada. Não segue o tema (é a marca do Claude, como na extensão).
pub fn cores_do_enviar(b: BotaoEnviar) -> (gpui::Hsla, gpui::Hsla, gpui::Hsla) {
    let claude: gpui::Hsla = gpui::rgb(COR_CLAUDE).into();
    let clara: gpui::Hsla = gpui::rgb(COR_CLAUDE_CLARA).into();
    let branco: gpui::Hsla = gpui::rgb(0xffffff).into();
    match b {
        BotaoEnviar::Desligado => (gpui::Hsla { a: 0.35, ..claude }, gpui::Hsla { a: 0.35, ..claude }, gpui::Hsla { a: 0.6, ..branco }),
        _ => (claude, clara, branco),
    }
}

/// O texto da caixa vazia, como o da extensão ("Ask Claude to edit…", "Ask Claude to plan", "Reply to Claude").
pub fn texto_da_caixa_vazia(fim: bool, ocupado: bool, tem_conversa: bool, modo: &str) -> &'static str {
    if fim {
        tr!("A sessão terminou.")
    } else if ocupado || tem_conversa {
        tr!("Responder ao Claude…")
    } else if modo == "plan" {
        tr!("Peça ao Claude para planejar…")
    } else {
        tr!("Peça ao Claude para editar…")
    }
}

/// O quanto a barra aperta na largura dada (a caixa numa aba dividida): 0 tudo; 1 o modo e o Remote Control viram
/// só o ícone; 2 saem também o relógio e o esforço, e os agentes ficam só com o número; 3 saem o anel e o modelo
/// (o `/model` continua). Largura 0 = ainda não medida.
pub fn aperto_da_barra(largura: f32) -> u8 {
    match largura {
        l if l <= 0.0 || l >= 600.0 => 0,
        l if l >= 470.0 => 1,
        l if l >= 360.0 => 2,
        _ => 3,
    }
}

// ---------------------------------------------------------------- ditado (voxtype)

/// Teclas seguidas que formam uma rajada: as últimas 4 dentro de 120 ms (ninguém digita assim).
const MIN_TECLAS: usize = 4;
const JANELA_MS: i64 = 120;
/// O Enter precisa vir logo depois da última tecla da rajada.
const DEPOIS_MS: i64 = 80;
const GUARDADAS: usize = 16;

/// O Enter em `agora` faz parte de uma rajada de teclas digitadas por máquina?
pub fn em_rajada(tempos: &[i64], agora: i64) -> bool {
    if tempos.len() < MIN_TECLAS {
        return false;
    }
    let ultima = tempos[tempos.len() - 1];
    if agora - ultima > DEPOIS_MS || agora < ultima {
        return false;
    }
    ultima - tempos[tempos.len() - MIN_TECLAS] <= JANELA_MS
}

#[derive(Default)]
pub struct Rajada {
    tempos: Vec<i64>,
}

impl Rajada {
    pub fn tecla(&mut self, em: i64) {
        self.tempos.push(em);
        if self.tempos.len() > GUARDADAS {
            self.tempos.remove(0);
        }
    }

    /// Este Enter veio no meio de um ditado? (a quebra de linha conta como parte da rajada)
    pub fn enter_do_ditado(&mut self, em: i64) -> bool {
        let sim = em_rajada(&self.tempos, em);
        if sim {
            self.tempos.push(em);
        }
        sim
    }
}

// ---------------------------------------------------------------- o cartão do pedido

/// O que o cartão faz quando a pessoa decide.
#[derive(Clone, Debug, PartialEq)]
pub enum Escolha {
    Aprovar(Option<usize>),
    Recusar,
    Responder(Vec<sessoes::Resposta>),
    /// Marcou uma opção (numa pergunta de várias escolhas, marca ou desmarca); a resposta vai no "Responder".
    Marcar { pergunta: usize, opcao: usize, varias: bool },
    /// Abre o campo do "Outro" da pergunta (a resposta com as palavras da pessoa).
    AbrirOutro(usize),
    /// Usa o texto do campo do "Outro" (Enter no campo faz o mesmo).
    UsarOutro,
    /// Fecha o campo do "Outro" sem mudar a resposta.
    FecharOutro,
    /// Mostra a pergunta (a aba dela, o "Voltar", o "Próxima").
    IrPara(usize),
    /// Plano aprovado, passando para outro modo (na mesma resposta).
    AprovarPlano(String),
    /// Abre o campo do motivo (recusar com motivo; no plano, "Continuar planejando" com o que mudar).
    AbrirMotivo,
    /// Recusa com o texto do campo do motivo (o Claude vê).
    RecusarComMotivo,
    /// Fecha o campo do motivo sem decidir.
    FecharMotivo,
}

type AoEscolher = Rc<dyn Fn(Escolha, &mut Window, &mut App)>;
type Campo = gpui::Entity<gpui_kit::component::input::InputState>;

/// As respostas marcadas no cartão de perguntas, por pergunta (`AskQuestion.index`).
pub type Marcadas = std::collections::HashMap<usize, sessoes::Resposta>;

/// Marca a opção: numa pergunta de várias escolhas, liga ou desliga; numa de uma só, fica só ela (e o "Outro" sai).
pub fn marcar(m: &mut Marcadas, pergunta: usize, opcao: usize, varias: bool) {
    let r = m.entry(pergunta).or_insert_with(|| sessoes::Resposta { pergunta, ..Default::default() });
    if !varias {
        r.opcoes = vec![opcao];
        r.outro = None;
    } else if let Some(i) = r.opcoes.iter().position(|&o| o == opcao) {
        r.opcoes.remove(i);
    } else {
        r.opcoes.push(opcao);
        r.opcoes.sort_unstable();
    }
    if r.opcoes.is_empty() && r.outro.is_none() {
        m.remove(&pergunta);
    }
}

/// O texto do "Outro" (vazio tira). Numa pergunta de uma escolha só, ele vale no lugar da opção marcada.
pub fn escrever_outro(m: &mut Marcadas, pergunta: usize, texto: &str, varias: bool) {
    let texto = texto.trim();
    let r = m.entry(pergunta).or_insert_with(|| sessoes::Resposta { pergunta, ..Default::default() });
    if texto.is_empty() {
        r.outro = None;
    } else {
        r.outro = Some(texto.to_string());
        if !varias {
            r.opcoes.clear();
        }
    }
    if r.opcoes.is_empty() && r.outro.is_none() {
        m.remove(&pergunta);
    }
}

fn respondida(m: &Marcadas, q: &nucleo::tipos::AskQuestion) -> bool {
    m.get(&q.index).is_some_and(|r| !r.opcoes.is_empty() || r.outro.is_some())
}

/// A pergunta que os números do teclado escolhem: a primeira sem resposta (todas respondidas: a última).
pub fn pergunta_ativa<'a>(p: &'a PermissionRequestInfo, m: &Marcadas) -> Option<&'a nucleo::tipos::AskQuestion> {
    p.questions.iter().find(|q| !respondida(m, q)).or(p.questions.last())
}

/// A pergunta à vista no cartão: a da aba escolhida (`aba`, se ainda é uma das perguntas) ou a ativa.
pub fn pergunta_visivel<'a>(p: &'a PermissionRequestInfo, m: &Marcadas, aba: Option<usize>) -> Option<&'a nucleo::tipos::AskQuestion> {
    aba.and_then(|a| p.questions.iter().find(|q| q.index == a)).or_else(|| pergunta_ativa(p, m))
}

/// Para onde o cartão vai depois de responder a pergunta `atual`: a próxima sem resposta (depois dela; senão, desde o
/// começo). Todas respondidas: fica nela.
pub fn depois_de_responder(p: &PermissionRequestInfo, m: &Marcadas, atual: usize) -> usize {
    let pos = p.questions.iter().position(|q| q.index == atual).unwrap_or(0);
    let (antes, depois) = p.questions.split_at((pos + 1).min(p.questions.len()));
    depois.iter().chain(antes.iter()).find(|q| !respondida(m, q)).map_or(atual, |q| q.index)
}

/// Uma pergunta só, de uma escolha só: escolher já responde (sem o "Responder").
pub fn responde_na_hora(p: &PermissionRequestInfo, q: &nucleo::tipos::AskQuestion) -> bool {
    p.questions.len() == 1 && !q.multi_select
}

/// As respostas para mandar, na ordem das perguntas (só quando todas têm resposta).
pub fn respostas(p: &PermissionRequestInfo, m: &Marcadas) -> Option<Vec<sessoes::Resposta>> {
    p.questions.iter().map(|q| m.get(&q.index).filter(|_| respondida(m, q)).cloned()).collect()
}

/// Uma linha de opção do cartão: o seletor (id), o texto, a explicação embaixo e o que ela faz.
#[derive(Clone, Debug, PartialEq)]
pub struct Opcao {
    pub id: String,
    pub rotulo: String,
    pub descricao: Option<String>,
    pub escolha: Escolha,
}

/// As opções de uma pergunta, com o "Outro…" no fim.
pub fn opcoes_da_pergunta(p: &PermissionRequestInfo, q: &nucleo::tipos::AskQuestion) -> Vec<Opcao> {
    let na_hora = responde_na_hora(p, q);
    let mut v: Vec<Opcao> = q
        .options
        .iter()
        .map(|o| Opcao {
            id: format!("opc:{}:{}:{}", p.id, q.index, o.index),
            rotulo: o.label.clone(),
            descricao: o.description.clone(),
            escolha: if na_hora {
                Escolha::Responder(vec![sessoes::Resposta { pergunta: q.index, opcoes: vec![o.index], outro: None }])
            } else {
                Escolha::Marcar { pergunta: q.index, opcao: o.index, varias: q.multi_select }
            },
        })
        .collect();
    v.push(Opcao {
        id: format!("outro:{}:{}", p.id, q.index),
        rotulo: tr!("Outro…").into(),
        descricao: Some(tr!("Responder com as suas palavras").into()),
        escolha: Escolha::AbrirOutro(q.index),
    });
    v
}

/// As opções de um pedido de permissão (ou do plano), na ordem dos números, como no Claude Code.
pub fn opcoes_do_pedido(p: &PermissionRequestInfo) -> Vec<Opcao> {
    let id = &p.id;
    if p.tool == "ExitPlanMode" {
        return vec![
            Opcao {
                id: format!("p1:{id}"),
                rotulo: tr!("Sim, e aceitar as edições").into(),
                descricao: Some(tr!("Começa a fazer e edita os arquivos sem perguntar").into()),
                escolha: Escolha::AprovarPlano("acceptEdits".into()),
            },
            Opcao {
                id: format!("p2:{id}"),
                rotulo: tr!("Sim, pedindo permissão").into(),
                descricao: Some(tr!("Começa a fazer e pergunta antes de cada edição").into()),
                escolha: Escolha::AprovarPlano("default".into()),
            },
            Opcao {
                id: format!("p3:{id}"),
                rotulo: tr!("Não, continuar planejando…").into(),
                descricao: Some(tr!("Diga o que mudar no plano").into()),
                escolha: Escolha::AbrirMotivo,
            },
        ];
    }
    let mut v = vec![Opcao { id: format!("ok:{id}"), rotulo: tr!("Sim").into(), descricao: None, escolha: Escolha::Aprovar(None) }];
    for s in &p.suggestions {
        let (rotulo, descricao) = match &s.mode {
            Some(m) => (trf!("Sim, e mudar para \"{modo}\"", modo = rotulo_modo(m)), None),
            None => (tr!("Sim, e não perguntar de novo").into(), Some(format!("{} ({})", s.rules.join(", "), destino(&s.destination)))),
        };
        v.push(Opcao { id: format!("sug:{id}:{}", s.index), rotulo, descricao, escolha: Escolha::Aprovar(Some(s.index)) });
    }
    v.push(Opcao { id: format!("rec:{id}"), rotulo: tr!("Não").into(), descricao: None, escolha: Escolha::Recusar });
    v.push(Opcao {
        id: format!("recm:{id}"),
        rotulo: tr!("Não, e dizer o que fazer diferente…").into(),
        descricao: Some(tr!("O Claude vê o motivo").into()),
        escolha: Escolha::AbrirMotivo,
    });
    v
}

/// O que o número `n` (1–9) do teclado escolhe no cartão: nas perguntas, a opção da pergunta à vista.
pub fn escolha_do_numero(p: &PermissionRequestInfo, m: &Marcadas, aba: Option<usize>, n: usize) -> Option<Escolha> {
    let i = n.checked_sub(1).filter(|_| n <= 9)?;
    let opcoes = if p.questions.is_empty() { opcoes_do_pedido(p) } else { opcoes_da_pergunta(p, pergunta_visivel(p, m, aba)?) };
    opcoes.into_iter().nth(i).map(|o| o.escolha)
}

fn botao(id: String, rotulo: String, primario: bool, t: &Tema, ao: impl Fn(&mut Window, &mut App) + 'static) -> impl IntoElement {
    let seletor = id.clone();
    div()
        .id(SharedString::from(id))
        .debug_selector(move || seletor)
        .h(px(26.))
        .px(px(12.))
        .flex()
        .items_center()
        .rounded(px(6.))
        .when(primario, |d| d.bg(t.destaque).text_color(t.janela))
        .when(!primario, |d| d.bg(t.el_fundo).text_color(t.texto).hover(|d| d.bg(t.el_hover)))
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .on_click(move |_, w, cx| ao(w, cx))
        .child(rotulo)
}

/// O número da opção, como uma tecla.
fn tecla(n: usize, t: &Tema, c: &CoresTerm) -> impl IntoElement {
    div()
        .flex_none()
        .min_w(px(18.))
        .h(px(18.))
        .px(px(4.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .border_1()
        .border_color(t.linha_forte)
        .text_size(px(11.))
        .text_color(c.dim)
        .child(n.to_string())
}

/// A marca à esquerda da opção: o círculo (uma escolha) ou a caixinha (várias).
#[derive(Clone, Copy)]
enum Marca {
    Nenhuma,
    Circulo(bool),
    Caixa(bool),
}

fn marca_el(m: Marca, t: &Tema) -> Option<AnyElement> {
    let (marcada, redonda) = match m {
        Marca::Nenhuma => return None,
        Marca::Circulo(x) => (x, true),
        Marca::Caixa(x) => (x, false),
    };
    let base = div()
        .flex_none()
        .size(px(15.))
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(if marcada { t.destaque } else { t.linha_forte })
        .when(redonda, |d| d.rounded_full())
        .when(!redonda, |d| d.rounded(px(3.)));
    Some(
        match (marcada, redonda) {
            (true, true) => base.child(div().size(px(7.)).rounded_full().bg(t.destaque)),
            (true, false) => base.bg(t.destaque).text_size(px(10.)).text_color(t.janela).child("✓"),
            _ => base,
        }
        .into_any_element(),
    )
}

/// Uma linha de opção: a marca, o texto com a explicação embaixo e o número à direita.
fn linha(o: Opcao, numero: Option<usize>, marca: Marca, t: &Tema, c: &CoresTerm, ao: AoEscolher) -> AnyElement {
    let Opcao { id, rotulo, descricao, escolha } = o;
    let seletor = id.clone();
    let marcada = matches!(marca, Marca::Circulo(true) | Marca::Caixa(true));
    let hover = t.el_hover;
    div()
        .id(SharedString::from(id))
        .debug_selector(move || seletor)
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(10.))
        .py(px(6.))
        .rounded(px(6.))
        .border_1()
        .border_color(if marcada { t.destaque } else { t.linha })
        .bg(if marcada { t.selecionado } else { t.el_fundo })
        .hover(move |d| d.bg(hover))
        .cursor_pointer()
        .on_click(move |_, w, cx| ao(escolha.clone(), w, cx))
        .children(marca_el(marca, t))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().font_weight(FontWeight::MEDIUM).text_color(c.forte).child(rotulo))
                .children(descricao.map(|d| div().text_size(px(12.)).text_color(c.dim).child(d))),
        )
        .children(numero.filter(|n| *n <= 9).map(|n| tecla(n, t, c)))
        .into_any_element()
}

/// O cartão com a moldura: o ícone na cor do pedido, o título, um texto à direita e o corpo.
/// `icone`: o nome do ícone do Lucide (`hand`, `play`, `circle-question-mark`).
fn moldura(icone: &'static str, titulo: String, direita: Option<String>, corpo: gpui::Div, t: &Tema, c: &CoresTerm) -> AnyElement {
    let cor = t.st_esperando;
    div()
        .px(px(12.))
        .pt(px(8.))
        .pb(px(4.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .p(px(12.))
                .rounded(px(8.))
                .border_1()
                .border_color(cor.opacity(0.55))
                .bg(t.elevado)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_none()
                                .size(px(22.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(cor.opacity(0.18))
                                .text_color(cor)
                                .text_size(px(12.))
                                .child(svg().path(SharedString::from(format!("icons/{icone}.svg"))).size(px(13.)).text_color(cor)),
                        )
                        .child(div().flex_1().min_w_0().font_weight(FontWeight::SEMIBOLD).text_color(c.forte).child(titulo))
                        .children(direita.map(|d| div().flex_none().text_size(px(11.5)).text_color(c.dim).child(d))),
                )
                .child(corpo),
        )
        .into_any_element()
}

/// O rodapé: a dica dos números à esquerda e os botões à direita.
fn rodape(botoes: Vec<AnyElement>, c: &CoresTerm) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(div().flex_1().min_w_0().text_size(px(11.)).text_color(c.dim).child(tr!("Os números escolhem com a caixa de mensagem vazia")))
        .children(botoes)
}

/// Um campo de texto no cartão com os botões de mandar e de desistir (Enter manda, Esc desiste).
fn campo_com_botoes(ids: (String, String), campo: &Campo, mandar: String, escolhas: (Escolha, Escolha), t: &Tema, c: &CoresTerm, ao: AoEscolher) -> AnyElement {
    let (a1, a2) = (ao.clone(), ao);
    let (e1, e2) = escolhas;
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(div().px(px(8.)).py(px(3.)).rounded(px(6.)).border_1().border_color(t.destaque).bg(c.fundo).child(gpui_kit::component::input::Input::new(campo).appearance(false).bordered(false)))
        .child(
            div()
                .flex()
                .gap(px(6.))
                .child(botao(ids.0, mandar, true, t, move |w, cx| a1(e1.clone(), w, cx)))
                .child(botao(ids.1, tr!("Cancelar").into(), false, t, move |w, cx| a2(e2.clone(), w, cx))),
        )
        .into_any_element()
}

/// O campo do motivo aberto no cartão (recusar com motivo; no plano, o que mudar).
fn campo_do_motivo(id: &str, campo: &Campo, mandar: String, t: &Tema, c: &CoresTerm, ao: AoEscolher) -> AnyElement {
    campo_com_botoes((format!("mot-ok:{id}"), format!("mot-x:{id}")), campo, mandar, (Escolha::RecusarComMotivo, Escolha::FecharMotivo), t, c, ao)
}

fn destino(d: &str) -> &'static str {
    match d {
        "session" => tr!("só nesta sessão"),
        "localSettings" => tr!("neste projeto, só para você"),
        "projectSettings" => tr!("neste projeto, para todos (versionado)"),
        "userSettings" => tr!("em todos os projetos"),
        _ => "",
    }
}

/// O que o cartão mostra além do pedido: as respostas marcadas e os campos abertos.
pub struct EstadoDoCartao<'a> {
    pub marcadas: &'a Marcadas,
    /// O campo do motivo aberto (recusar com motivo; no plano, continuar planejando com o que mudar).
    pub motivo: Option<&'a Campo>,
    /// O campo do "Outro" aberto: a pergunta e o campo.
    pub outro: Option<(usize, &'a Campo)>,
    /// A pergunta escolhida nas abas (nada: a primeira sem resposta).
    pub aba: Option<usize>,
}

/// O cartão do pedido de permissão (ou das perguntas, ou do plano), acima da caixa de mensagem.
pub fn cartao(p: &PermissionRequestInfo, e: EstadoDoCartao, t: &Tema, c: &CoresTerm, ao: AoEscolher) -> AnyElement {
    let id = p.id.clone();
    let numeradas = |opcoes: Vec<Opcao>, ao: &AoEscolher| -> Vec<AnyElement> {
        opcoes.into_iter().enumerate().map(|(i, o)| linha(o, Some(i + 1), Marca::Nenhuma, t, c, ao.clone())).collect()
    };
    let corpo = div().flex().flex_col().gap(px(10.));
    // perguntas do AskUserQuestion
    if !p.questions.is_empty() {
        return cartao_de_perguntas(p, e, t, c, ao);
    }
    // o plano (sair do modo de planejar): "Continuar planejando…" abre o campo do que mudar, que vai ao Claude
    if p.tool == "ExitPlanMode" {
        let plano = p.input.clone().unwrap_or_default();
        let acoes = match e.motivo {
            Some(campo) => campo_do_motivo(&id, campo, tr!("Continuar planejando").into(), t, c, ao.clone()),
            None => div().flex().flex_col().gap(px(4.)).children(numeradas(opcoes_do_pedido(p), &ao)).child(rodape(vec![], c)).into_any_element(),
        };
        let corpo = corpo
            .child(
                div()
                    .id(SharedString::from(format!("plano:{id}")))
                    .max_h(px(240.))
                    .overflow_y_scroll()
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(t.linha)
                    .bg(c.fundo)
                    .child(markdown::render(&plano, &c.md)),
            )
            .child(acoes);
        return moldura("play", tr!("Terminou de planejar e quer começar").into(), None, corpo, t, c);
    }
    // pedido de permissão comum
    let (nome, args) = crate::conversa::split_tool_title(&p.title);
    let direita = p.subagent.clone().map(|s| trf!("pedido do subagente {nome}", nome = s)).or_else(|| (p.queued > 0).then(|| trf!("+{n} na fila", n = p.queued)));
    let corpo = corpo
        .when(!args.is_empty(), |d| d.child(div().min_w_0().truncate().font_family(t.fontes.editor.clone()).text_size(px(12.5)).text_color(c.args).child(args)))
        // o texto do pedido também rola (um comando enorme, como um heredoc, empurrava os botões e a caixa para fora)
        .when(!p.text.trim().is_empty(), |d| d.child(div().id(SharedString::from(format!("txt:{id}"))).max_h(px(160.)).overflow_y_scroll().text_color(c.dim).child(p.text.clone())))
        .when_some(p.input.clone().filter(|i| !i.trim().is_empty()), |d, i| {
            d.child(
                div()
                    .id(SharedString::from(format!("in:{id}")))
                    .max_h(px(160.))
                    .overflow_y_scroll()
                    .px(px(9.))
                    .py(px(5.))
                    .rounded(px(5.))
                    .bg(c.md.codigo_fundo)
                    .border_1()
                    .border_color(c.linha)
                    .font_family(t.fontes.editor.clone())
                    .text_size(px(12.5))
                    .text_color(c.entrada)
                    .child(i),
            )
        });
    // recusar com motivo: o campo no lugar das opções
    let corpo = match e.motivo {
        Some(campo) => corpo.child(campo_do_motivo(&id, campo, tr!("Recusar").into(), t, c, ao)),
        None => corpo.child(div().flex().flex_col().gap(px(4.)).children(numeradas(opcoes_do_pedido(p), &ao)).child(rodape(vec![], c))),
    };
    moldura("hand", trf!("Permitir {ferramenta}?", ferramenta = nome), direita, corpo, t, c)
}

fn cartao_de_perguntas(p: &PermissionRequestInfo, e: EstadoDoCartao, t: &Tema, c: &CoresTerm, ao: AoEscolher) -> AnyElement {
    let id = p.id.clone();
    let m = e.marcadas;
    let total = p.questions.len();
    let feitas = p.questions.iter().filter(|q| respondida(m, q)).count();
    // várias perguntas: uma por vez, com as abas em cima (como na extensão do Claude Code); o cartão não cresce além da
    // tela com muitas perguntas ou opções
    let Some(q) = pergunta_visivel(p, m, e.aba) else { return div().into_any_element() };
    let pos = p.questions.iter().position(|x| x.index == q.index).unwrap_or(0);
    let qi = q.index;
    let resposta = m.get(&qi);
    let opcoes = opcoes_da_pergunta(p, q);
    let n_opcoes = opcoes.len();
    let mut linhas: Vec<AnyElement> = Vec::new();
    for (i, mut o) in opcoes.into_iter().enumerate() {
        let numero = Some(i + 1);
        if i + 1 == n_opcoes {
            // o campo aberto fica no lugar do "Outro…"
            if let Some((_, campo)) = e.outro.filter(|(pq, _)| *pq == qi) {
                linhas.push(campo_com_botoes((format!("outro-ok:{id}:{qi}"), format!("outro-x:{id}:{qi}")), campo, tr!("Usar").into(), (Escolha::UsarOutro, Escolha::FecharOutro), t, c, ao.clone()));
                continue;
            }
            let escrito = resposta.and_then(|r| r.outro.clone());
            if let Some(texto) = &escrito {
                o.rotulo = trf!("Outro: {texto}", texto = texto);
                o.descricao = Some(tr!("Clique para mudar").into());
            }
            let marca = if q.multi_select { Marca::Caixa(escrito.is_some()) } else { Marca::Circulo(escrito.is_some()) };
            linhas.push(linha(o, numero, marca, t, c, ao.clone()));
            continue;
        }
        let marcada = resposta.is_some_and(|r| r.opcoes.contains(&q.options[i].index));
        let marca = if q.multi_select { Marca::Caixa(marcada) } else { Marca::Circulo(marcada) };
        linhas.push(linha(o, numero, marca, t, c, ao.clone()));
    }
    let chip = |h: String| div().flex_none().px(px(7.)).py(px(1.)).rounded(px(4.)).bg(t.st_esperando.opacity(0.16)).text_size(px(11.5)).text_color(t.st_esperando).child(h);
    let pergunta = div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                // com abas, o título curto já está na aba
                .when(total == 1, |d| d.children(q.header.clone().map(chip)))
                .child(div().flex_1().min_w_0().font_weight(FontWeight::SEMIBOLD).text_color(c.forte).child(q.question.clone())),
        )
        .when(q.multi_select, |d| d.child(div().text_size(px(11.5)).text_color(c.dim).child(tr!("Escolha uma ou mais"))))
        // as opções rolam quando passam da altura (a janela pequena, muitas opções)
        .child(div().id(SharedString::from(format!("opcoes:{id}:{qi}"))).debug_selector({
            let s = format!("opcoes:{id}:{qi}");
            move || s
        }).max_h(px(360.)).overflow_y_scroll().flex().flex_col().gap(px(4.)).children(linhas));
    let mut corpo = div().flex().flex_col().gap(px(10.));
    // as abas: o título curto de cada pergunta (ou o número), com o ✓ das respondidas
    if total > 1 {
        let abas = p.questions.iter().enumerate().map(|(i, x)| {
            let (on, feita) = (x.index == qi, respondida(m, x));
            let aid = format!("aba-perg:{id}:{}", x.index);
            let seletor = aid.clone();
            let a = ao.clone();
            let ir = x.index;
            div()
                .id(SharedString::from(aid))
                .debug_selector(move || seletor)
                .flex()
                .items_center()
                .gap(px(5.))
                .px(px(9.))
                .py(px(3.))
                .rounded(px(6.))
                .border_1()
                .border_color(if on { t.destaque } else { t.linha })
                .bg(if on { t.selecionado } else { t.el_fundo })
                .hover(|d| d.bg(t.el_hover))
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(if on { c.forte } else { c.dim })
                .on_click(move |_, w, cx| a(Escolha::IrPara(ir), w, cx))
                .child(x.header.clone().unwrap_or_else(|| trf!("Pergunta {n}", n = i + 1)))
                .when(feita, |d| d.child(div().text_color(c.ok).child("✓")))
                .into_any_element()
        });
        corpo = corpo.child(div().flex().flex_wrap().gap(px(6.)).children(abas));
    }
    corpo = corpo.child(pergunta);
    // os botões: Voltar e Próxima (com abas), Responder (manda tudo; uma pergunta só, de uma escolha só, o clique já
    // responde) e Não responder
    let mut botoes: Vec<AnyElement> = Vec::new();
    if total > 1 {
        if let Some(antes) = pos.checked_sub(1).and_then(|i| p.questions.get(i)) {
            let (a, ir) = (ao.clone(), antes.index);
            botoes.push(botao(format!("voltar:{id}"), tr!("Voltar").into(), false, t, move |w, cx| a(Escolha::IrPara(ir), w, cx)).into_any_element());
        }
        if let Some(depois) = p.questions.get(pos + 1) {
            let (a, ir) = (ao.clone(), depois.index);
            botoes.push(botao(format!("proxima:{id}"), tr!("Próxima").into(), false, t, move |w, cx| a(Escolha::IrPara(ir), w, cx)).into_any_element());
        }
    }
    if !responde_na_hora(p, q) {
        let prontas = respostas(p, m);
        let ok = prontas.is_some();
        let a = ao.clone();
        botoes.push(
            div()
                .opacity(if ok { 1.0 } else { 0.5 })
                .child(botao(format!("resp:{id}"), tr!("Responder").into(), true, t, move |w, cx| {
                    if let Some(r) = &prontas {
                        a(Escolha::Responder(r.clone()), w, cx)
                    }
                }))
                .into_any_element(),
        );
    }
    let a = ao.clone();
    botoes.push(botao(format!("rec:{id}"), tr!("Não responder").into(), false, t, move |w, cx| a(Escolha::Recusar, w, cx)).into_any_element());
    corpo = corpo.child(rodape(botoes, c));
    let titulo = if total == 1 { tr!("O Claude tem uma pergunta").to_string() } else { trf!("O Claude tem {n} perguntas", n = total) };
    let direita = (total > 1).then(|| trf!("{feitas} de {total} respondidas", feitas = feitas, total = total));
    moldura("circle-question-mark", titulo, direita, corpo, t, c)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn fim_da_saida_ultimas_linhas_sem_cores_e_so_o_ultimo_estado_da_linha() {
        let pasta = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/teste/fim-da-saida");
        std::fs::create_dir_all(&pasta).unwrap();
        let arq = pasta.join("b1.output");
        std::fs::write(&arq, "um\ndois\n\x1b[32mtrês\x1b[0m\r\nbaixando 10%\rbaixando 100%\n\n").unwrap();
        let c = arq.to_string_lossy().to_string();
        assert_eq!(fim_da_saida(&c, 3).as_deref(), Some("dois\ntrês\nbaixando 100%"));
        assert_eq!(fim_da_saida(&c, 10).as_deref(), Some("um\ndois\ntrês\nbaixando 100%"));
        std::fs::write(&arq, "").unwrap();
        assert_eq!(fim_da_saida(&c, 3).as_deref(), Some(""));
        // só o arquivo de saída do Claude Code
        let outro = pasta.join("b1.txt");
        std::fs::write(&outro, "x").unwrap();
        assert_eq!(fim_da_saida(&outro.to_string_lossy(), 3), None);
        assert_eq!(fim_da_saida(&pasta.join("nao-existe.output").to_string_lossy(), 3), None);
    }

    fn pedido_de_teste(v: serde_json::Value) -> PermissionRequestInfo {
        serde_json::from_value(v).unwrap()
    }

    fn duas_perguntas() -> PermissionRequestInfo {
        let q = |i: usize, multi: bool| serde_json::json!({"index": i, "question": "?", "multiSelect": multi, "options": [{"index": 0, "label": "a"}, {"index": 1, "label": "b"}]});
        pedido_de_teste(serde_json::json!({"id": "q", "tool": "AskUserQuestion", "questions": [q(0, false), q(1, true)]}))
    }

    #[test]
    fn marcar_e_o_outro() {
        let mut m = Marcadas::new();
        marcar(&mut m, 0, 1, false);
        marcar(&mut m, 0, 0, false);
        assert_eq!(m[&0].opcoes, vec![0]);
        // várias: liga e desliga; sem nada marcado, a pergunta volta a não ter resposta
        marcar(&mut m, 1, 1, true);
        marcar(&mut m, 1, 0, true);
        assert_eq!(m[&1].opcoes, vec![0, 1]);
        marcar(&mut m, 1, 0, true);
        marcar(&mut m, 1, 1, true);
        assert!(!m.contains_key(&1));
        // o Outro numa pergunta de uma escolha tira a opção; marcar uma opção tira o Outro
        escrever_outro(&mut m, 0, "  meu  ", false);
        assert_eq!((m[&0].opcoes.clone(), m[&0].outro.as_deref()), (vec![], Some("meu")));
        marcar(&mut m, 0, 1, false);
        assert_eq!((m[&0].opcoes.clone(), m[&0].outro.clone()), (vec![1], None));
        // de várias: o Outro soma; texto vazio tira
        escrever_outro(&mut m, 1, "x", true);
        marcar(&mut m, 1, 0, true);
        assert_eq!((m[&1].opcoes.clone(), m[&1].outro.as_deref()), (vec![0], Some("x")));
        escrever_outro(&mut m, 1, " ", true);
        assert_eq!(m[&1].outro, None);
    }

    #[test]
    fn a_pergunta_a_vista_e_a_seguinte() {
        let q = |i: usize| serde_json::json!({"index": i, "question": "?", "options": [{"index": 0, "label": "a"}]});
        let p = pedido_de_teste(serde_json::json!({"id": "t", "tool": "AskUserQuestion", "questions": [q(0), q(1), q(2)]}));
        let mut m = Marcadas::new();
        // sem aba escolhida, a primeira sem resposta; a aba de uma pergunta que não existe não vale
        assert_eq!(pergunta_visivel(&p, &m, None).map(|q| q.index), Some(0));
        assert_eq!(pergunta_visivel(&p, &m, Some(2)).map(|q| q.index), Some(2));
        assert_eq!(pergunta_visivel(&p, &m, Some(9)).map(|q| q.index), Some(0));
        // respondeu a do meio: vai para a seguinte; respondeu a última: volta à primeira sem resposta
        marcar(&mut m, 1, 0, false);
        assert_eq!(depois_de_responder(&p, &m, 1), 2);
        marcar(&mut m, 2, 0, false);
        assert_eq!(depois_de_responder(&p, &m, 2), 0);
        // todas respondidas: fica onde está
        marcar(&mut m, 0, 0, false);
        assert_eq!(depois_de_responder(&p, &m, 0), 0);
    }

    #[test]
    fn numeros_e_respostas_das_perguntas() {
        let p = duas_perguntas();
        let mut m = Marcadas::new();
        assert_eq!(pergunta_ativa(&p, &m).map(|q| q.index), Some(0));
        assert_eq!(escolha_do_numero(&p, &m, None, 2), Some(Escolha::Marcar { pergunta: 0, opcao: 1, varias: false }));
        // o último número é o Outro; além dele, nada
        assert_eq!(escolha_do_numero(&p, &m, None, 3), Some(Escolha::AbrirOutro(0)));
        assert_eq!(escolha_do_numero(&p, &m, None, 4), None);
        assert_eq!(escolha_do_numero(&p, &m, None, 0), None);
        assert_eq!(respostas(&p, &m), None);
        marcar(&mut m, 0, 1, false);
        assert_eq!(pergunta_ativa(&p, &m).map(|q| q.index), Some(1));
        assert_eq!(escolha_do_numero(&p, &m, None, 1), Some(Escolha::Marcar { pergunta: 1, opcao: 0, varias: true }));
        // com a aba de volta na primeira, o número vale nela
        assert_eq!(escolha_do_numero(&p, &m, Some(0), 1), Some(Escolha::Marcar { pergunta: 0, opcao: 0, varias: false }));
        marcar(&mut m, 1, 0, true);
        // todas respondidas: os números ficam na última; as respostas vão na ordem das perguntas
        assert_eq!(pergunta_ativa(&p, &m).map(|q| q.index), Some(1));
        let r = respostas(&p, &m).unwrap();
        assert_eq!(r.iter().map(|r| (r.pergunta, r.opcoes.clone())).collect::<Vec<_>>(), vec![(0, vec![1]), (1, vec![0])]);
        // uma pergunta só, de uma escolha: o número já responde
        let uma = pedido_de_teste(serde_json::json!({"id": "u", "tool": "AskUserQuestion", "questions": [{"index": 0, "question": "?", "options": [{"index": 0, "label": "a"}]}]}));
        assert_eq!(escolha_do_numero(&uma, &Marcadas::new(), None, 1), Some(Escolha::Responder(vec![sessoes::Resposta { pergunta: 0, opcoes: vec![0], outro: None }])));
    }

    #[test]
    fn numeros_da_permissao_e_do_plano() {
        let p = pedido_de_teste(serde_json::json!({"id": "p", "tool": "Bash", "suggestions": [
            {"index": 0, "rules": ["Bash(npm test:*)"], "destination": "localSettings"}, {"index": 1, "mode": "acceptEdits", "destination": "session"}]}));
        let o = opcoes_do_pedido(&p);
        assert_eq!(o.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["ok:p", "sug:p:0", "sug:p:1", "rec:p", "recm:p"]);
        assert_eq!(o[1].descricao.as_deref(), Some("Bash(npm test:*) (neste projeto, só para você)"));
        let m = Marcadas::new();
        assert_eq!(escolha_do_numero(&p, &m, None, 1), Some(Escolha::Aprovar(None)));
        assert_eq!(escolha_do_numero(&p, &m, None, 3), Some(Escolha::Aprovar(Some(1))));
        assert_eq!(escolha_do_numero(&p, &m, None, 4), Some(Escolha::Recusar));
        assert_eq!(escolha_do_numero(&p, &m, None, 5), Some(Escolha::AbrirMotivo));
        assert_eq!(escolha_do_numero(&p, &m, None, 6), None);
        let plano = pedido_de_teste(serde_json::json!({"id": "x", "tool": "ExitPlanMode"}));
        assert_eq!(escolha_do_numero(&plano, &m, None, 1), Some(Escolha::AprovarPlano("acceptEdits".into())));
        assert_eq!(escolha_do_numero(&plano, &m, None, 3), Some(Escolha::AbrirMotivo));
    }

    #[test]
    fn modos_e_modelo() {
        assert_eq!(proximo_modo("default"), "acceptEdits");
        // como no Claude Code: depois do plan vem o auto, e dele volta ao começo; o bypass nunca entra no ciclo
        assert_eq!(proximo_modo("acceptEdits"), "plan");
        assert_eq!(proximo_modo("plan"), "auto");
        assert_eq!(proximo_modo("auto"), "default");
        assert_eq!(proximo_modo("bypassPermissions"), "default");
        assert_eq!(proximo_modo("dontAsk"), "default");
        assert!(!CICLO_MODOS.contains(&"bypassPermissions"));
        assert_eq!(modos_do_menu("default"), ["default", "acceptEdits", "plan", "auto"]);
        assert_eq!(modos_do_menu("dontAsk"), ["default", "acceptEdits", "plan", "auto", "dontAsk"]);
        assert_eq!(rotulo_modo("plan"), "Planejar");
        assert_eq!(nome_do_modelo(Some("claude-opus-5-5"), &[]), "Opus 5.5");
        // igual ao app original: a data entra como versão (a expressão é a mesma do nativo-modelo.ts)
        assert_eq!(nome_do_modelo(Some("claude-sonnet-4-20250514"), &[]), "Sonnet 4.20250514");
        assert_eq!(nome_do_modelo(Some("claude-haiku-5-5[1m]"), &[]), "Haiku 5.5 1M");
        assert_eq!(nome_do_modelo(None, &[]), "Modelo");
        assert_eq!(porcentagem_contexto(Some(50_000), Some(200_000)), Some(25));
        assert_eq!(porcentagem_contexto(Some(1), None), None);
    }

    fn modelo(value: &str, resolvido: Option<&str>, esforcos: &[&str]) -> NativoModelo {
        NativoModelo { value: value.into(), display_name: value.into(), description: None, resolved_model: resolvido.map(Into::into), esforcos: esforcos.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn modo_curto_e_icone() {
        assert_eq!(rotulo_curto_modo("auto"), "Auto");
        assert_eq!(rotulo_curto_modo("default"), "Pedir permissão");
        assert_eq!(rotulo_curto_modo("acceptEdits"), "Aceitar edições");
        assert_eq!(rotulo_curto_modo("plan"), "Planejar");
        assert_eq!(rotulo_curto_modo("outro"), "outro");
        assert_eq!(icone_modo("auto"), "zap");
        assert_eq!(icone_modo("default"), "hand");
        assert_eq!(icone_modo("plan"), "list-checks");
    }

    #[test]
    fn modelo_usado_de_verdade_e_esforco() {
        let todos = ["low", "medium", "high", "xhigh", "max"];
        let lista = vec![modelo("default", Some("claude-opus-5-5"), &todos), modelo("sonnet", Some("claude-sonnet-5-0-20261001"), &["low", "high"]), modelo("haiku", Some("claude-haiku-5-5"), &[])];
        // antes de tudo: o padrão da lista
        let mut est = NativoEstado { modelos: lista.clone(), ..Default::default() };
        assert_eq!(rotulo_modelo(&est), "Opus 5.5");
        assert_eq!(niveis_esforco(&est).len(), 5);
        // o init traz o id: acha pelo id que o valor escolhe
        est.modelo = Some("claude-opus-5-5".into());
        assert_eq!(modelo_escolhido(&est).unwrap().value, "default");
        est.esforco = Some("high".into());
        assert_eq!(esforco_do_chip(&est).as_deref(), Some("Alto"));
        // trocou para o sonnet: o escolhido até a primeira resposta (sem a data); o esforço só se o modelo tiver
        est.modelo = Some("sonnet".into());
        assert_eq!(rotulo_modelo(&est), "Sonnet 5.0");
        assert_eq!(niveis_esforco(&est), ["low", "high"]);
        est.esforco = Some("max".into());
        assert_eq!(esforco_do_chip(&est), None);
        // a resposta veio de outro modelo: vale o que respondeu
        est.modelo_servido = Some("claude-haiku-5-5".into());
        assert_eq!(rotulo_modelo(&est), "Haiku 5.5");
        // haiku sem esforço: sem a palavra ao lado
        est.modelo = Some("haiku".into());
        est.esforco = None;
        assert!(niveis_esforco(&est).is_empty());
        assert_eq!(esforco_do_chip(&est), None);
        // sem lista: o id do init
        let so_id = NativoEstado { modelo: Some("claude-opus-5-5[1m]".into()), ..Default::default() };
        assert_eq!(rotulo_modelo(&so_id), "Opus 5.5 1M");
        assert_eq!(rotulo_modelo(&NativoEstado::default()), "Modelo");
        assert_eq!(rotulo_esforco("xhigh"), "Extra alto");
    }

    #[test]
    fn cor_do_anel_do_contexto() {
        assert_eq!(nivel_contexto(0), NivelContexto::Folgado);
        assert_eq!(nivel_contexto(59), NivelContexto::Folgado);
        assert_eq!(nivel_contexto(60), NivelContexto::Enchendo);
        assert_eq!(nivel_contexto(84), NivelContexto::Enchendo);
        assert_eq!(nivel_contexto(85), NivelContexto::Cheio);
        assert_eq!(nivel_contexto(100), NivelContexto::Cheio);
        assert_eq!(dica_contexto(37), "37% do contexto usado · 63% livre até compactar sozinho");
    }

    #[test]
    fn relogio_do_cache_do_prompt() {
        let c = NativoCache { ancora: Some(1_000), ttl_ms: Some(3_600_000), tokens: Some(150_000), compactado_em: None };
        // logo depois: 60 min; um minuto depois, 59m (arredonda para cima, como a extensão)
        assert_eq!(janela_cache(Some(&c), 1_000), JanelaCache::Quente { minutos: 60 });
        let j = janela_cache(Some(&c), 61_000);
        assert_eq!(j, JanelaCache::Quente { minutos: 59 });
        assert_eq!(rotulo_cache(&j).as_deref(), Some("59m"));
        assert!(dica_cache(&j).contains("59 min"));
        // passou da hora: frio, sem texto, e a dica diz quanto põe de novo
        let fria = janela_cache(Some(&c), 1_000 + 3_600_000 + 5 * 60_000);
        assert_eq!(fria, JanelaCache::Fria { compactado: false, parado_ms: 3_900_000, tokens: Some(150_000) });
        assert_eq!(rotulo_cache(&fria), None);
        assert!(dica_cache(&fria).contains("1h 5m") && dica_cache(&fria).contains("150k"));
        // sem validade conhecida ou sem nada: nada
        assert_eq!(janela_cache(Some(&NativoCache { ttl_ms: None, ..c.clone() }), 2_000), JanelaCache::Desconhecida);
        assert_eq!(janela_cache(None, 2_000), JanelaCache::Desconhecida);
        // compactada
        let comp = janela_cache(Some(&NativoCache { compactado_em: Some(5_000), ..c }), 6_000);
        assert!(matches!(comp, JanelaCache::Fria { compactado: true, .. }));
        assert!(dica_cache(&comp).contains("compactada"));
    }

    fn sub(id: &str, pai: &str, status: AgentStatus, inicio: i64) -> AgentInfo {
        let mut a: AgentInfo = serde_json::from_value(serde_json::json!({
            "id": id, "kind": "sub", "status": "idle", "stats": { "toolCalls": 0, "tokensIn": 0, "tokensOut": 0, "subagents": 0 }
        }))
        .unwrap();
        a.parent_id = Some(pai.into());
        a.status = status;
        a.started_at = inicio;
        a
    }

    #[test]
    fn agentes_rodando_do_agente() {
        let agentes = vec![
            sub("s2", "eu", AgentStatus::Working, 20),
            sub("s1", "eu", AgentStatus::Waiting, 10),
            sub("s3", "eu", AgentStatus::Done, 5),
            sub("s4", "outro", AgentStatus::Working, 1),
            sub("s5", "eu", AgentStatus::Idle, 2),
        ];
        let v = agentes_rodando("eu", &agentes);
        assert_eq!(v.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["s1", "s2"]);
        assert_eq!(rotulo_agentes(v.len()), "2 agentes");
        assert_eq!(rotulo_agentes(1), "1 agente");
        assert!(agentes_rodando("ninguem", &agentes).is_empty());
    }

    #[test]
    fn enviar_parar_e_texto_da_caixa() {
        assert_eq!(botao_enviar(false, false, false), BotaoEnviar::Desligado);
        assert_eq!(botao_enviar(true, false, false), BotaoEnviar::Enviar);
        assert_eq!(botao_enviar(false, true, false), BotaoEnviar::Parar);
        assert_eq!(botao_enviar(true, true, false), BotaoEnviar::NaFila);
        assert_eq!(botao_enviar(true, false, true), BotaoEnviar::Desligado);
        assert_eq!(texto_da_caixa_vazia(false, false, false, "default"), "Peça ao Claude para editar…");
        assert_eq!(texto_da_caixa_vazia(false, false, false, "plan"), "Peça ao Claude para planejar…");
        assert_eq!(texto_da_caixa_vazia(false, false, true, "default"), "Responder ao Claude…");
        assert_eq!(texto_da_caixa_vazia(false, true, false, "default"), "Responder ao Claude…");
        assert_eq!(texto_da_caixa_vazia(true, false, true, "default"), "A sessão terminou.");
    }

    #[test]
    fn enviar_na_cor_do_claude_com_a_seta_branca() {
        let claude: gpui::Hsla = gpui::rgb(0xD97757).into();
        let branco: gpui::Hsla = gpui::rgb(0xffffff).into();
        for b in [BotaoEnviar::Enviar, BotaoEnviar::NaFila, BotaoEnviar::Parar] {
            let (fundo, hover, frente) = cores_do_enviar(b);
            assert_eq!((fundo, frente), (claude, branco), "{b:?}");
            // o hover um pouco mais claro
            assert!(hover.l > fundo.l, "{b:?}");
        }
        // desligado: a mesma cor, apagada
        let (fundo, hover, frente) = cores_do_enviar(BotaoEnviar::Desligado);
        assert_eq!(gpui::Hsla { a: 1.0, ..fundo }, claude);
        assert!(fundo.a < 0.5 && frente.a < 1.0);
        assert_eq!(hover, fundo);
    }

    #[test]
    fn barra_aperta_quando_a_caixa_fica_estreita() {
        assert_eq!(aperto_da_barra(0.0), 0);
        assert_eq!(aperto_da_barra(900.0), 0);
        assert_eq!(aperto_da_barra(520.0), 1);
        assert_eq!(aperto_da_barra(400.0), 2);
        assert_eq!(aperto_da_barra(250.0), 3);
    }

    #[test]
    fn rajada_do_ditado() {
        // 4 teclas em 30 ms e o Enter logo depois: é o ditado
        assert!(em_rajada(&[0, 10, 20, 30], 40));
        // gente digitando
        assert!(!em_rajada(&[0, 150, 300, 450], 460));
        // Enter muito depois da rajada
        assert!(!em_rajada(&[0, 10, 20, 30], 200));
        let mut r = Rajada::default();
        for t in [0, 5, 10, 15] {
            r.tecla(t);
        }
        assert!(r.enter_do_ditado(20));
    }
}
