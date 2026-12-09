//! As tarefas de todos os projetos (o botão de lista na barra de cima): as abertas por prazo — atrasadas, hoje, esta
//! semana, depois e sem prazo —, cada uma com o projeto dela. Marca direto daqui; o nome do projeto leva à aba Tarefas
//! dele. Relida a cada 2 s enquanto aberta (o Claude pode marcar nesse meio tempo).

use super::*;
use crate::tarefas::vista::{cabecalho_dia, caixa, caixa_colorida, cor_da_urgencia, feitas_do_dia, troca};
use crate::tarefas::{self as tf, Lista, Urgencia};
use std::path::PathBuf;

const RELER_MS: u64 = 2_000;
/// O número de atrasadas e de hoje no botão: os arquivos são olhados a cada 2 s (só a data de mudança) e recontados
/// quando algum muda (aqui, na aba de um projeto ou pelo Claude), e de novo a cada 10 min (o dia vira).
const OLHAR_MS: u64 = 2_000;
const RECONTAR_MS: u64 = 600_000;

pub(super) struct Projeto {
    pub sala: PathBuf,
    pub nome: String,
    pub arquivo: PathBuf,
    pub lista: Lista,
}

#[derive(Default)]
pub(super) struct TodasTarefas {
    pub projetos: Vec<Projeto>,
    pub carregado: bool,
    /// As feitas, separadas por dia, no lugar das abertas.
    pub vendo_feitas: bool,
    pub erro: Option<String>,
}

fn ler_todas() -> Vec<Projeto> {
    tf::todos()
        .into_iter()
        .map(|(sala, arquivo, lista)| {
            // o nome do título da lista ("# Tarefas · Sales System"), senão o da pasta
            let nome = lista.titulo().or_else(|| sala.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_else(|| sala.display().to_string());
            Projeto { sala, nome, arquivo, lista }
        })
        .collect()
}

/// Os arquivos de tarefas e a data de mudança de cada um (para saber se algo mudou sem ler).
fn assinatura() -> Vec<(PathBuf, Option<std::time::SystemTime>)> {
    let Ok(rd) = std::fs::read_dir(tf::pasta()) else { return Vec::new() };
    let mut v: Vec<_> = rd.flatten().map(|e| (e.path(), e.metadata().and_then(|m| m.modified()).ok())).filter(|(p, _)| p.extension().is_some_and(|x| x == "md")).collect();
    v.sort();
    v
}

/// Atrasadas e de hoje, em todos os projetos.
fn urgentes(projetos: &[Projeto]) -> usize {
    let hoje = tf::hoje();
    projetos.iter().flat_map(|p| p.lista.tarefas.iter()).filter(|t| !t.feita && t.campos.prazo.is_some_and(|d| d <= hoje)).count()
}

impl Principal {
    /// Conta as urgentes para o botão (na abertura e a cada minuto).
    pub(super) fn vigiar_tarefas(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut antes: Option<Vec<(PathBuf, Option<std::time::SystemTime>)>> = None;
            let mut contado = std::time::Instant::now();
            loop {
                let agora = cx.background_executor().spawn(async { assinatura() }).await;
                if antes.as_ref() != Some(&agora) || contado.elapsed() > Duration::from_millis(RECONTAR_MS) {
                    antes = Some(agora);
                    contado = std::time::Instant::now();
                    let n = cx.background_executor().spawn(async { urgentes(&ler_todas()) }).await;
                    let vivo = this.update(cx, |p: &mut Principal, cx| {
                        if p.tarefas_urgentes != n {
                            p.tarefas_urgentes = n;
                            cx.notify();
                        }
                    });
                    if vivo.is_err() {
                        break;
                    }
                }
                cx.background_executor().timer(Duration::from_millis(OLHAR_MS)).await;
            }
        })
        .detach();
    }

    pub(super) fn alternar_todas_tarefas(&mut self, cx: &mut Context<Self>) {
        if self.todas_tarefas.is_some() {
            self.todas_tarefas = None;
            cx.notify();
            return;
        }
        self.todas_tarefas = Some(TodasTarefas::default());
        self.recarregar_todas_tarefas(cx);
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(RELER_MS)).await;
            let aberta = this.update(cx, |p: &mut Principal, cx| {
                let aberta = p.todas_tarefas.is_some();
                if aberta {
                    p.recarregar_todas_tarefas(cx);
                }
                aberta
            });
            if !matches!(aberta, Ok(true)) {
                break;
            }
        })
        .detach();
        cx.notify();
    }

    fn recarregar_todas_tarefas(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let projetos = cx.background_executor().spawn(async { ler_todas() }).await;
            let _ = this.update(cx, |p: &mut Principal, cx| {
                p.tarefas_urgentes = urgentes(&projetos);
                if let Some(tt) = p.todas_tarefas.as_mut() {
                    tt.projetos = projetos;
                    tt.carregado = true;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn marcar_de_fora(&mut self, k: usize, i: usize, cx: &mut Context<Self>) {
        let Some(tt) = self.todas_tarefas.as_mut() else { return };
        let Some(p) = tt.projetos.get(k) else { return };
        let Some(t) = p.lista.tarefas.get(i) else { return };
        let (linha, texto) = (t.linha, p.lista.linhas[t.linha].clone());
        let r = tf::mudar(&p.arquivo, &p.sala, &p.nome, |l| match l.achar(linha, &texto) {
            Some(i) => {
                l.alternar(i, tf::hoje());
                true
            }
            None => false,
        });
        match r {
            Ok(l) => {
                tt.projetos[k].lista = l;
                tt.erro = None;
            }
            Err(e) => tt.erro = Some(trf!("Não consegui gravar: {e}", e)),
        }
        self.tarefas_urgentes = urgentes(&tt.projetos);
        cx.notify();
    }

    /// Leva à aba Tarefas do projeto (a sala do escritório, ou só a pasta, se ela não está na barra lateral).
    fn ir_para_tarefas(&mut self, sala: PathBuf, nome: String, cx: &mut Context<Self>) {
        let snap = self.escritorio.read(cx).snapshot.clone();
        let caminho = sala.to_string_lossy().to_string();
        let room = snap.rooms.iter().find(|r| r.path.trim_end_matches(nucleo::caminhos::SEPARADORES) == caminho.trim_end_matches(nucleo::caminhos::SEPARADORES)).cloned().or_else(|| {
            serde_json::from_value::<nucleo::tipos::RoomInfo>(serde_json::json!({ "id": caminho, "name": nome, "path": caminho })).ok()
        });
        let Some(room) = room else { return };
        if snap.rooms.iter().any(|r| r.id == room.id) {
            self.abrir_sala(&room.id, cx);
        } else {
            self.garantir_ide(&room, &snap, cx);
        }
        if let Some((_, ide)) = &self.ide {
            ide.update(cx, |i, cx| i.mostrar_tarefas(cx));
        }
        self.todas_tarefas = None;
        cx.notify();
    }

    /// As feitas de todos os projetos por dia; dentro do dia, por projeto (o nome leva às tarefas dele) e por seção.
    fn feitas_de_todos(&self, tt: &TodasTarefas, t: &Tema, ui: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let hoje = tf::hoje();
        let cores: Vec<(String, gpui::Hsla)> = self.escritorio.read(cx).snapshot.rooms.iter().map(|r| (r.path.trim_end_matches(nucleo::caminhos::SEPARADORES).to_string(), cor_da_sala(r.seed))).collect();
        let mut out = Vec::new();
        let grupos = tf::feitas_por_dia(tt.projetos.iter().enumerate().flat_map(|(k, p)| p.lista.tarefas.iter().enumerate().map(move |(i, t)| ((k, i), t))));
        for (dia, itens) in grupos {
            let claude = itens.iter().filter(|(k, i)| tt.projetos[*k].lista.tarefas[*i].campos.feita_pelo_claude).count();
            out.push(cabecalho_dia(dia, hoje, itens.len(), claude, None, t, ui));
            // os projetos do dia, na ordem dos nomes
            let mut projetos: Vec<usize> = itens.iter().map(|(k, _)| *k).collect::<HashSet<_>>().into_iter().collect();
            projetos.sort_by_key(|k| tt.projetos[*k].nome.to_lowercase());
            for k in projetos {
                let p = &tt.projetos[k];
                let do_projeto: Vec<usize> = itens.iter().filter(|(x, _)| *x == k).map(|(_, i)| *i).collect();
                let c = p.sala.to_string_lossy();
                let cor = cores.iter().find(|(x, _)| x == c.trim_end_matches(nucleo::caminhos::SEPARADORES)).map(|(_, c)| *c).unwrap_or(t.apagado);
                let (sala, nome) = (p.sala.clone(), p.nome.clone());
                out.push(
                    div()
                        .id(SharedString::from(format!("feitas-proj:{}:{k}", dia.map(|d| d.to_string()).unwrap_or_default())))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .mt(px(6.))
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(5.))
                        .text_color(t.texto)
                        .font_weight(FontWeight::SEMIBOLD)
                        .hover(|d| d.bg(t.hover))
                        .tooltip(crate::dica::dica(tr!("Abrir as tarefas deste projeto")))
                        .on_click(cx.listener(move |this, _, _, cx| this.ir_para_tarefas(sala.clone(), nome.clone(), cx)))
                        .child(div().size(px(8.)).rounded(px(2.)).bg(cor))
                        .child(p.nome.clone())
                        .child(div().font_weight(FontWeight::NORMAL).text_size(px(ui * 0.75)).text_color(t.fraco).child(do_projeto.len().to_string()))
                        .into_any_element(),
                );
                let caixa_de = |i: usize, cor: gpui::Hsla| {
                    caixa_colorida(SharedString::from(format!("feita-caixa:{k}:{i}")), true, false, cor, t).on_click(cx.listener(move |this, _, _, cx| this.marcar_de_fora(k, i, cx))).into_any_element()
                };
                out.extend(feitas_do_dia(&p.lista, &do_projeto, &k.to_string(), &caixa_de, t, ui).into_iter().map(|e| div().pl(px(12.)).child(e).into_any_element()));
            }
        }
        out
    }

    pub(super) fn render_todas_tarefas(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tt = self.todas_tarefas.as_ref()?;
        let t = Tema::global(cx).clone();
        let ui = t.fontes.ui_tamanho;
        let v = window.viewport_size();
        let largura = (f32::from(v.width) - 32.).min(820.);
        let altura = (f32::from(v.height) * 0.9).min(900.);
        let hoje = tf::hoje();
        let cores: Vec<(String, gpui::Hsla)> = self.escritorio.read(cx).snapshot.rooms.iter().map(|r| (r.path.trim_end_matches(nucleo::caminhos::SEPARADORES).to_string(), cor_da_sala(r.seed))).collect();
        let cor_do_projeto = |sala: &PathBuf| {
            let c = sala.to_string_lossy();
            cores.iter().find(|(p, _)| p == c.trim_end_matches(nucleo::caminhos::SEPARADORES)).map(|(_, c)| *c).unwrap_or(t.apagado)
        };
        // (urgência ou sem prazo, prazo, projeto, tarefa)
        let mut itens: Vec<(Option<Urgencia>, Option<chrono::NaiveDate>, usize, usize)> = Vec::new();
        for (k, p) in tt.projetos.iter().enumerate() {
            for (i, tarefa) in p.lista.tarefas.iter().enumerate() {
                if tarefa.feita || tarefa.pai.is_some() {
                    continue;
                }
                let u = tarefa.campos.prazo.map(|d| tf::rotulo_prazo(d, hoje).1);
                itens.push((u, tarefa.campos.prazo, k, i));
            }
        }
        itens.sort_by_key(|x| (x.0.is_none(), x.0, x.1, x.2, x.3));
        let grupos: [(Option<Urgencia>, &str); 5] = [(Some(Urgencia::Atrasada), tr!("Atrasadas")), (Some(Urgencia::Hoje), tr!("Hoje")), (Some(Urgencia::Semana), tr!("Esta semana")), (Some(Urgencia::Depois), tr!("Mais para frente")), (None, tr!("Sem prazo"))];
        let mut corpo: Vec<AnyElement> = Vec::new();
        let feitas: usize = tt.projetos.iter().map(|p| p.lista.tarefas.iter().filter(|t| t.feita).count()).sum();
        let grupos: Vec<(Option<Urgencia>, &str)> = if tt.vendo_feitas { Vec::new() } else { grupos.to_vec() };
        if tt.vendo_feitas {
            corpo = self.feitas_de_todos(tt, &t, ui, cx);
        }
        for (u, titulo) in grupos {
            let do_grupo: Vec<&(Option<Urgencia>, Option<chrono::NaiveDate>, usize, usize)> = itens.iter().filter(|x| x.0 == u).collect();
            if do_grupo.is_empty() {
                continue;
            }
            let cor_titulo = u.map(|u| if matches!(u, Urgencia::Atrasada | Urgencia::Hoje) { cor_da_urgencia(&t, u) } else { t.apagado }).unwrap_or(t.apagado);
            corpo.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .mt(px(16.))
                    .mb(px(4.))
                    .px(px(6.))
                    .child(div().text_size(px(ui * 0.8)).font_weight(FontWeight::SEMIBOLD).text_color(cor_titulo).child(titulo.to_uppercase()))
                    .child(div().text_size(px(ui * 0.75)).text_color(t.fraco).child(do_grupo.len().to_string()))
                    .into_any_element(),
            );
            for (_, prazo, k, i) in do_grupo {
                let (k, i) = (*k, *i);
                let p = &tt.projetos[k];
                let tarefa = &p.lista.tarefas[i];
                let filhos: Vec<usize> = p.lista.filhos(i).collect();
                let feitos = filhos.iter().filter(|f| p.lista.tarefas[**f].feita).count();
                let (sala, nome) = (p.sala.clone(), p.nome.clone());
                let cor = cor_do_projeto(&p.sala);
                corpo.push(
                    div()
                        .id(SharedString::from(format!("todas:{k}:{i}")))
                        .flex()
                        .items_start()
                        .gap(px(10.))
                        .px(px(6.))
                        .py(px(5.))
                        .rounded(px(6.))
                        .hover(|d| d.bg(t.hover))
                        .child(caixa(SharedString::from(format!("todas-caixa:{k}:{i}")), false, false, &t).on_click(cx.listener(move |this, _, _, cx| this.marcar_de_fora(k, i, cx))))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_wrap()
                                .items_baseline()
                                .gap_x(px(10.))
                                .child(div().max_w_full().text_color(t.texto).child(tarefa.texto().to_string()))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .text_size(px(ui * 0.8))
                                        .children(tarefa.secao.clone().map(|s| div().text_color(t.fraco).child(s)))
                                        .when(!filhos.is_empty(), |d| d.child(div().text_color(t.apagado).child(format!("{feitos}/{}", filhos.len()))))
                                        .when(tarefa.campos.repete.is_some(), |d| d.child(icone("repeat").size(px(12.)).text_color(t.apagado))),
                                ),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("todas-proj:{k}:{i}")))
                                .flex_none()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .px(px(6.))
                                .rounded(px(5.))
                                .text_size(px(ui * 0.8))
                                .text_color(t.apagado)
                                .hover(|d| d.bg(t.hover).text_color(t.texto))
                                .tooltip(crate::dica::dica(tr!("Abrir as tarefas deste projeto")))
                                .on_click(cx.listener(move |this, _, _, cx| this.ir_para_tarefas(sala.clone(), nome.clone(), cx)))
                                .child(div().size(px(7.)).rounded(px(2.)).bg(cor))
                                .child(p.nome.clone()),
                        )
                        .child(div().flex_none().w(px(110.)).flex().justify_end().text_size(px(ui * 0.8)).children(prazo.map(|d| {
                            let (rotulo, u) = tf::rotulo_prazo(d, hoje);
                            div().text_color(cor_da_urgencia(&t, u)).child(rotulo)
                        })))
                        .into_any_element(),
                );
            }
        }
        let abertas = itens.len();
        let vazio = if tt.vendo_feitas { feitas == 0 } else { itens.is_empty() };
        let resumo = if !tt.carregado {
            tr!("Carregando…").to_string()
        } else if vazio || tt.vendo_feitas {
            String::new()
        } else {
            let projetos = itens.iter().map(|x| x.2).collect::<HashSet<_>>().len();
            if projetos == 1 { trf!("{n} abertas em 1 projeto", n = itens.len()) } else { trf!("{n} abertas em {projetos} projetos", n = itens.len(), projetos) }
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::rgba(0x00000066))
                .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| {
                    this.todas_tarefas = None;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("todas-tarefas")
                        .w(px(largura))
                        .max_h(px(altura))
                        .flex()
                        .flex_col()
                        .rounded(px(10.))
                        .border_1()
                        .border_color(t.linha_forte)
                        .bg(t.elevado)
                        .shadow_lg()
                        .text_size(px(ui * 0.875))
                        .text_color(t.texto)
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap(px(12.))
                                .px(px(22.))
                                .pt(px(16.))
                                .child(div().text_size(px(16.)).font_weight(FontWeight::BOLD).child(tr!("Tarefas")))
                                .child(div().text_color(t.apagado).child(resumo))
                                .child(div().flex_1())
                                .child(troca(
                                    [(tr!("Abertas"), abertas, !tt.vendo_feitas), (tr!("Feitas"), feitas, tt.vendo_feitas)],
                                    &t,
                                    cx.listener(|this, i: &usize, _, cx| {
                                        if let Some(tt) = this.todas_tarefas.as_mut() {
                                            tt.vendo_feitas = *i == 1;
                                        }
                                        cx.notify();
                                    }),
                                ))
                                .child(
                                    div()
                                        .id("todas-fechar")
                                        .size(px(26.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(px(6.))
                                        .hover(|d| d.bg(t.hover))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.todas_tarefas = None;
                                            cx.notify();
                                        }))
                                        .child(icone("x").size(px(14.)).text_color(t.fraco)),
                                ),
                        )
                        .children(tt.erro.clone().map(|e| div().px(px(22.)).pt(px(6.)).text_color(t.erro).child(e)))
                        .child(
                            div()
                                .id("todas-lista")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .px(px(16.))
                                .pb(px(18.))
                                .when(vazio && tt.carregado, |d| {
                                    d.child(
                                        div()
                                            .py(px(36.))
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .gap(px(6.))
                                            .text_color(t.apagado)
                                            .child(div().text_color(t.texto).child(if tt.vendo_feitas { tr!("Nada marcado como feito ainda") } else { tr!("Nenhuma tarefa aberta") }))
                                            .child(tr!("Cada projeto tem a aba Tarefas na IDE (ao lado de Arquivos). As de todos aparecem aqui, por prazo.")),
                                    )
                                })
                                .children(corpo),
                        ),
                )
                .into_any_element(),
        )
    }
}
