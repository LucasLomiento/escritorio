//! A conversa nativa na interface (port de `client/src/ui/nativo.ts`, `nativo-modelo.ts`, `rajada.ts` e do cartão de
//! permissão de `permission.ts`): rótulos dos modos, o nome do modelo, o contexto, a rajada do ditado e o cartão do
//! pedido (aprovar, sempre permitir, recusar, perguntas e plano).

use crate::conversa::CoresTerm;
use crate::markdown;
use crate::tema::Tema;
use gpui::prelude::FluentBuilder;
use gpui::{div, px, AnyElement, App, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nucleo::tipos::{NativoModelo, PermissionRequestInfo};
use std::rc::Rc;

/// Ordem do Shift+Tab (como no Claude Code).
pub const CICLO_MODOS: [&str; 3] = ["default", "acceptEdits", "plan"];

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
    base.push("auto".into());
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
    /// Plano aprovado, passando para outro modo.
    AprovarPlano(String),
}

type AoEscolher = Rc<dyn Fn(Escolha, &mut Window, &mut App)>;

fn botao(id: String, rotulo: String, primario: bool, t: &Tema, ao: impl Fn(&mut Window, &mut App) + 'static) -> impl IntoElement {
    div()
        .id(SharedString::from(id))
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

fn destino(d: &str) -> &'static str {
    match d {
        "session" => tr!("só nesta sessão"),
        "localSettings" => tr!("neste projeto, só para você"),
        "projectSettings" => tr!("neste projeto, para todos (versionado)"),
        "userSettings" => tr!("em todos os projetos"),
        _ => "",
    }
}

/// O cartão do pedido de permissão (ou das perguntas, ou do plano), acima da caixa de mensagem.
pub fn cartao(p: &PermissionRequestInfo, marcadas: &std::collections::HashMap<usize, usize>, t: &Tema, c: &CoresTerm, ao: AoEscolher) -> AnyElement {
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
        corpo = corpo
            .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.st_esperando).child(tr!("Terminou de planejar e quer começar")))
            .child(div().id(SharedString::from(format!("plano:{id}"))).max_h(px(220.)).overflow_y_scroll().child(markdown::render(&plano, &c.md)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .child(botao(format!("p1:{id}"), tr!("✓ Aprovar e aceitar edições").into(), true, t, move |w, cx| a1(Escolha::AprovarPlano("acceptEdits".into()), w, cx)))
                    .child(botao(format!("p2:{id}"), tr!("Aprovar, pedindo permissão").into(), false, t, move |w, cx| a2(Escolha::AprovarPlano("default".into()), w, cx)))
                    .child(botao(format!("p3:{id}"), tr!("Continuar planejando…").into(), false, t, move |w, cx| a3(Escolha::Recusar, w, cx))),
            );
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
    let a2 = ao;
    botoes = botoes.child(botao(format!("rec:{id}"), tr!("✕ Recusar").into(), false, t, move |w, cx| a2(Escolha::Recusar, w, cx)));
    div().border_t_1().border_color(c.linha).child(corpo.child(botoes)).into_any_element()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn modos_e_modelo() {
        assert_eq!(proximo_modo("default"), "acceptEdits");
        assert_eq!(proximo_modo("plan"), "default");
        assert_eq!(proximo_modo("auto"), "default");
        assert_eq!(rotulo_modo("plan"), "Planejar");
        assert_eq!(nome_do_modelo(Some("claude-opus-5-5"), &[]), "Opus 5.5");
        // igual ao app original: a data entra como versão (a expressão é a mesma do nativo-modelo.ts)
        assert_eq!(nome_do_modelo(Some("claude-sonnet-4-20250514"), &[]), "Sonnet 4.20250514");
        assert_eq!(nome_do_modelo(Some("claude-haiku-5-5[1m]"), &[]), "Haiku 5.5 1M");
        assert_eq!(nome_do_modelo(None, &[]), "Modelo");
        assert_eq!(porcentagem_contexto(Some(50_000), Some(200_000)), Some(25));
        assert_eq!(porcentagem_contexto(Some(1), None), None);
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
