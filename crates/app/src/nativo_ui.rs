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
use gpui::{div, px, AnyElement, App, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nucleo::tipos::{AgentInfo, AgentKind, AgentStatus, Ms, NativoCache, NativoEstado, NativoModelo, PermissionRequestInfo};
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
pub enum Escolha {
    Aprovar(Option<usize>),
    Recusar,
    Responder(Vec<sessoes::Resposta>),
    /// Marcou uma opção de uma das perguntas (com mais de uma pergunta, a resposta vai no "✓ Responder").
    Marcar { pergunta: usize, opcao: usize },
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

fn botao(id: String, rotulo: String, primario: bool, t: &Tema, ao: impl Fn(&mut Window, &mut App) + 'static) -> impl IntoElement {
    let seletor = id.clone();
    div()
        .id(SharedString::from(id))
        .debug_selector(move || seletor)
        .h(px(26.))
        .px(px(10.))
        .flex()
        .items_center()
        .rounded(px(6.))
        .when(primario, |d| d.bg(t.selecionado))
        .when(!primario, |d| d.bg(t.el_fundo))
        .hover(|d| d.bg(t.el_hover))
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.texto)
        .on_click(move |_, w, cx| ao(w, cx))
        .child(rotulo)
}

/// O campo do motivo aberto no cartão: o texto e os botões de mandar e de desistir (Enter manda, Esc desiste).
fn campo_do_motivo(id: &str, campo: &gpui::Entity<gpui_kit::component::input::InputState>, mandar: String, t: &Tema, c: &CoresTerm, ao: AoEscolher) -> AnyElement {
    let (a1, a2) = (ao.clone(), ao);
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(div().px(px(8.)).py(px(3.)).rounded(px(5.)).border_1().border_color(c.linha).bg(t.el_fundo).child(gpui_kit::component::input::Input::new(campo).appearance(false).bordered(false)))
        .child(
            div()
                .flex()
                .gap(px(6.))
                .child(botao(format!("mot-ok:{id}"), mandar, true, t, move |w, cx| a1(Escolha::RecusarComMotivo, w, cx)))
                .child(botao(format!("mot-x:{id}"), tr!("Cancelar").into(), false, t, move |w, cx| a2(Escolha::FecharMotivo, w, cx))),
        )
        .into_any_element()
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

/// O cartão do pedido de permissão (ou das perguntas, ou do plano), acima da caixa de mensagem. `motivo`: o campo do
/// motivo aberto (recusar com motivo; no plano, continuar planejando com o que mudar).
pub fn cartao(
    p: &PermissionRequestInfo,
    marcadas: &std::collections::HashMap<usize, usize>,
    motivo: Option<&gpui::Entity<gpui_kit::component::input::InputState>>,
    t: &Tema,
    c: &CoresTerm,
    ao: AoEscolher,
) -> AnyElement {
    let id = p.id.clone();
    let mut corpo = div().flex().flex_col().gap(px(8.)).px(px(16.)).pt(px(10.)).pb(px(4.));
    // perguntas do AskUserQuestion: cada opção responde (uma pergunta só: o clique já manda)
    if !p.questions.is_empty() {
        corpo = corpo.child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.st_esperando).child(tr!("Perguntas do agente")));
        for q in &p.questions {
            let qi = q.index;
            corpo = corpo.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .children(q.header.clone().map(|h| div().px(px(6.)).rounded(px(4.)).bg(t.el_fundo).text_color(c.dim).child(h)))
                            .child(div().font_weight(FontWeight::BOLD).text_color(c.forte).child(q.question.clone())),
                    )
                    .children(q.options.iter().map(|o| {
                        let ao = ao.clone();
                        let oi = o.index;
                        let uma = p.questions.len() == 1;
                        let marcada = marcadas.get(&qi) == Some(&oi);
                        div()
                            .id(SharedString::from(format!("opc:{id}:{qi}:{oi}")))
                            .flex()
                            .gap(px(8.))
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(5.))
                            .when(marcada, |d| d.bg(t.selecionado))
                            .hover(|d| d.bg(t.hover))
                            .on_click(move |_, w, cx| {
                                // uma pergunta só: o clique já responde
                                if uma {
                                    ao(Escolha::Responder(vec![sessoes::Resposta { pergunta: qi, opcoes: vec![oi], outro: None }]), w, cx)
                                } else {
                                    ao(Escolha::Marcar { pergunta: qi, opcao: oi }, w, cx)
                                }
                            })
                            .child(div().text_color(if marcada { t.destaque } else { c.dim }).child(if marcada { "●" } else { "○" }))
                            .child(div().text_color(c.texto).child(o.label.clone()))
                            .children(o.description.clone().map(|d| div().text_color(c.dim).child(format!("— {d}"))))
                    })),
            );
        }
        let ao2 = ao.clone();
        let mut botoes = div().flex().gap(px(6.));
        if p.questions.len() > 1 {
            let todas = p.questions.iter().all(|q| marcadas.contains_key(&q.index));
            let respostas: Vec<sessoes::Resposta> =
                p.questions.iter().filter_map(|q| marcadas.get(&q.index).map(|o| sessoes::Resposta { pergunta: q.index, opcoes: vec![*o], outro: None })).collect();
            let ao3 = ao.clone();
            botoes = botoes.child(
                div()
                    .opacity(if todas { 1.0 } else { 0.5 })
                    .child(botao(format!("resp:{id}"), tr!("✓ Responder").into(), true, t, move |w, cx| {
                        if todas {
                            ao3(Escolha::Responder(respostas.clone()), w, cx)
                        }
                    })),
            );
        }
        botoes = botoes.child(botao(format!("rec:{id}"), tr!("Recusar").into(), false, t, move |w, cx| ao2(Escolha::Recusar, w, cx)));
        corpo = corpo.child(botoes);
        return div().border_t_1().border_color(c.linha).child(corpo).into_any_element();
    }
    // o plano (sair do modo de planejar)
    if p.tool == "ExitPlanMode" {
        let plano = p.input.clone().unwrap_or_default();
        let (a1, a2, a3) = (ao.clone(), ao.clone(), ao.clone());
        // "Continuar planejando…" abre o campo: o texto (o que mudar) vai ao Claude, que continua no modo de planejar
        let acoes = match motivo {
            Some(campo) => campo_do_motivo(&id, campo, tr!("Continuar planejando").into(), t, c, ao.clone()),
            None => div()
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .child(botao(format!("p1:{id}"), tr!("✓ Aprovar e aceitar edições").into(), true, t, move |w, cx| a1(Escolha::AprovarPlano("acceptEdits".into()), w, cx)))
                .child(botao(format!("p2:{id}"), tr!("Aprovar, pedindo permissão").into(), false, t, move |w, cx| a2(Escolha::AprovarPlano("default".into()), w, cx)))
                .child(botao(format!("p3:{id}"), tr!("Continuar planejando…").into(), false, t, move |w, cx| a3(Escolha::AbrirMotivo, w, cx)))
                .into_any_element(),
        };
        corpo = corpo
            .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.st_esperando).child(tr!("Terminou de planejar e quer começar")))
            .child(div().id(SharedString::from(format!("plano:{id}"))).max_h(px(220.)).overflow_y_scroll().child(markdown::render(&plano, &c.md)))
            .child(acoes);
        return div().border_t_1().border_color(c.linha).child(corpo).into_any_element();
    }
    // pedido de permissão comum
    let (nome, args) = crate::conversa::split_tool_title(&p.title);
    corpo = corpo
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().text_color(t.st_esperando).child("✋"))
                .child(div().font_weight(FontWeight::BOLD).text_color(c.forte).child(nome))
                .child(div().min_w_0().truncate().text_color(c.args).child(args)),
        )
        .child(div().text_color(t.apagado).child(p.text.clone()))
        .when_some(p.input.clone().filter(|i| !i.trim().is_empty()), |d, i| {
            d.child(
                div()
                    .id(SharedString::from(format!("in:{id}")))
                    .max_h(px(160.))
                    .overflow_y_scroll()
                    .px(px(9.))
                    .py(px(5.))
                    .rounded(px(5.))
                    .bg(gpui::rgba(0x0000004d))
                    .border_1()
                    .border_color(c.linha)
                    .text_color(c.entrada)
                    .child(i),
            )
        });
    // recusar com motivo: o campo no lugar dos botões
    if let Some(campo) = motivo {
        return div().border_t_1().border_color(c.linha).child(corpo.child(campo_do_motivo(&id, campo, tr!("✕ Recusar").into(), t, c, ao))).into_any_element();
    }
    let mut botoes = div().flex().flex_wrap().gap(px(6.));
    let a1 = ao.clone();
    botoes = botoes.child(botao(format!("ok:{id}"), tr!("✓ Aprovar").into(), true, t, move |w, cx| a1(Escolha::Aprovar(None), w, cx)));
    for s in &p.suggestions {
        let a = ao.clone();
        let idx = s.index;
        let rotulo = match &s.mode {
            Some(m) => trf!("✓ Aprovar e mudar para \"{modo}\"", modo = rotulo_modo(m)),
            None => trf!("Aprovar e não perguntar de novo: {regras} ({destino})", regras = s.rules.join(", "), destino = destino(&s.destination)),
        };
        botoes = botoes.child(botao(format!("sug:{id}:{idx}"), rotulo, false, t, move |w, cx| a(Escolha::Aprovar(Some(idx)), w, cx)));
    }
    let (a2, a3) = (ao.clone(), ao);
    botoes = botoes.child(botao(format!("rec:{id}"), tr!("✕ Recusar").into(), false, t, move |w, cx| a2(Escolha::Recusar, w, cx)));
    botoes = botoes.child(botao(format!("recm:{id}"), tr!("Recusar com motivo…").into(), false, t, move |w, cx| a3(Escolha::AbrirMotivo, w, cx)));
    div().border_t_1().border_color(c.linha).child(corpo.child(botoes)).into_any_element()
}

#[cfg(test)]
mod testes {
    use super::*;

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
