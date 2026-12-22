//! Os projetos vazios na barra lateral (o modelo e o arquivo em `crate::vazios`): o cabeçalho (o clique abre ou recolhe;
//! recolhido, a soma dos presentes dos de dentro e o ponto piscando de quem espera você), o menu (Adicionar projeto
//! aqui…, Recolher, Renomear…, Remover), "Adicionar projeto vazio…", "Mover para …" e "Tirar do projeto vazio" no menu
//! do projeto, e arrastar o cabeçalho de um projeto para dentro de um vazio (ou para o espaço vazio embaixo, para fora).

use super::menus::{pasta_escolhida, AlvoNome};
use super::*;
use crate::menu::ItemMenu;
use crate::vazios::{self as vz, ItemLateral, VazioArvore};

/// Um projeto (a sala) arrastado pelo cabeçalho na barra lateral.
#[derive(Clone)]
pub struct ArrastoSala {
    pub id: String,
}

/// Um projeto vazio arrastado pelo cabeçalho na barra lateral (para mudar a ordem dos projetos vazios).
#[derive(Clone)]
pub struct ArrastoVazio {
    pub id: String,
}

impl Principal {
    /// O arquivo dos projetos vazios: ao lado do `interface.json` (nos testes, na pasta temporária dele).
    pub(super) fn arquivo_vazios(&self) -> std::path::PathBuf {
        self.arquivo_interface.with_file_name(vz::ARQUIVO)
    }

    pub(super) fn gravar_vazios(&mut self, cx: &mut Context<Self>) {
        if let Err(e) = vz::gravar(&self.arquivo_vazios(), &self.vazios) {
            self.avisar(trf!("Não deu: {erro}", erro = e), cx);
        }
    }

    /// O primeiro nível da barra lateral: os projetos vazios e as salas de fora (buscando, a lista plana).
    pub(super) fn itens_da_lateral(&self, snap: &OfficeSnapshot, filtro: &modelo::Filtro) -> Vec<ItemLateral> {
        // na ordem escolhida arrastando (`snap_na_ordem`; as conversas, `ordem_lateral`)
        let mut itens = vz::itens_da_lateral(&self.snap_na_ordem(snap), filtro, Self::casa(snap).as_deref(), &self.soltas_pela_pasta(snap), &self.vazios);
        crate::ordem_lateral::aplicar(&mut itens, &self.ordem_agentes);
        // os Guardados ficam sempre embaixo (vazios até o primeiro projeto ser arrastado para lá); buscando, não
        let filtrando = !filtro.consulta.trim().is_empty() || !filtro.contas_ocultas.is_empty();
        if !filtrando && !self.vazios.iter().any(|v| v.id == vz::GUARDADOS) {
            itens.push(ItemLateral::Vazio(VazioArvore { id: vz::GUARDADOS.into(), nome: vz::nome_visivel(vz::GUARDADOS, ""), filhos: Vec::new() }));
        }
        itens
    }

    /// Um projeto vazio solto sobre outro: muda de lugar com ele (descendo, fica depois; subindo, antes). Os projetos
    /// vazios ficam em cima, na ordem do arquivo deles.
    pub(super) fn reordenar_vazio(&mut self, arrastado: &str, alvo: &str, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.vazios.iter().map(|v| v.id.clone()).collect();
        let Some(ordem) = mover_na_lista(ids, arrastado, alvo) else { return };
        self.vazios.sort_by_key(|v| ordem.iter().position(|x| *x == v.id));
        self.gravar_vazios(cx);
        cx.notify();
    }

    /// Uma conversa solta sobre outra da mesma sala: muda de lugar com ela e, se a outra está noutro grupo (`projeto`),
    /// vai para o grupo dela.
    pub(super) fn reordenar_agente(&mut self, arrastado: &str, alvo: &str, sala: &str, projeto: Option<String>, cx: &mut Context<Self>) {
        let snap = self.escritorio.read(cx).snapshot.clone();
        if snap.agents.iter().find(|a| a.id == arrastado).is_some_and(|a| a.project != projeto) {
            self.mover_para_projeto(arrastado.to_string(), projeto, cx);
        }
        let filtro = modelo::Filtro { consulta: self.consulta.clone(), ..Default::default() };
        let itens = self.itens_da_lateral(&snap, &filtro);
        let Some(irmaos) = crate::ordem_lateral::agentes_da_sala(&itens, sala) else { return };
        // só as conversas que ainda existem ficam na lista
        self.ordem_agentes.retain(|id| snap.agents.iter().any(|a| &a.id == id));
        if crate::ordem_lateral::reordenar(&mut self.ordem_agentes, &irmaos, arrastado, alvo) {
            self.gravar_interface();
            cx.notify();
        }
    }

    /// Abre o que está acima da sala na barra lateral (as salas-mães e o projeto vazio), para ela aparecer.
    pub(super) fn abrir_caminho_da_sala(&mut self, snap: &OfficeSnapshot, sala_id: &str) {
        let casa = Self::casa(snap);
        let soltas = self.soltas_pela_pasta(snap);
        for m in vz::maes_na_lateral(snap, sala_id, casa.as_deref(), &soltas, &self.vazios) {
            self.recolhidas.remove(&m);
        }
        if let Some(v) = vz::vazio_onde_aparece(snap, sala_id, casa.as_deref(), &soltas, &self.vazios) {
            self.recolhidas.remove(&v);
        }
    }

    /// A sala posta num projeto vazio sem a mãe dela (pela pasta): fica separada da mãe por isso, e o menu não oferece
    /// "Mostrar como projeto separado" nem "Mostrar dentro de …".
    pub(super) fn separada_pelo_vazio(&self, snap: &OfficeSnapshot, sala_id: &str) -> bool {
        let soltas = self.soltas_pela_pasta(snap);
        !soltas.contains(sala_id) && vz::soltas_efetivas(snap, Self::casa(snap).as_deref(), &soltas, &self.vazios).contains(sala_id)
    }

    pub(super) fn item_da_lateral(&self, item: &ItemLateral, snap: &OfficeSnapshot, agora: i64, cx: &mut Context<Self>) -> AnyElement {
        match item {
            ItemLateral::Sala(s) => self.sala(s, snap, agora, cx),
            ItemLateral::Vazio(v) => self.vazio(v, snap, agora, cx),
        }
    }

    /// Um projeto vazio: o cabeçalho e, aberto, os projetos de dentro um degrau para dentro (ou, sem nenhum, o aviso
    /// apagado que abre o seletor de pastas).
    fn vazio(&self, v: &VazioArvore, snap: &OfficeSnapshot, agora: i64, cx: &mut Context<Self>) -> AnyElement {
        let t = Tema::global(cx).clone();
        let id = v.id.clone();
        let recolhido = self.recolhidas.contains(&id);
        let esperando = recolhido && v.alguem_esperando();
        let grupo = SharedString::from(format!("vazio-g:{id}"));
        let (alternar, menu, mais, soltar, soltar_marca) = (id.clone(), id.clone(), id.clone(), id.clone(), id.clone());
        let cabecalho = div()
            .id(SharedString::from(format!("vazio:{id}")))
            .debug_selector(|| format!("vazio:{id}"))
            .group(grupo.clone())
            .relative()
            .flex()
            .items_center()
            .h(px(32.))
            .pl(px(24.))
            .pr(px(8.))
            .rounded(px(6.))
            .hover(|d| d.bg(t.hover))
            // o clique só abre ou recolhe (não há sessão nem IDE)
            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                if ev.click_count() < 2 {
                    this.alternar_sala(&alternar);
                    cx.notify();
                }
            }))
            .on_mouse_down(gpui::MouseButton::Right, cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                this.menu_do_vazio(&menu, f32::from(e.position.x), f32::from(e.position.y), cx);
            }))
            // arrastar o cabeçalho muda a ordem dos projetos vazios (solto noutro, com a linha de onde ele entra)
            .on_drag(ArrastoVazio { id: id.clone() }, {
                let nome = v.nome.clone();
                move |_, _, _, cx| cx.new(|_| FantasmaAgente { nome: nome.clone() })
            })
            .drag_over::<ArrastoVazio>({
                let (alvo, ordem) = (id.clone(), self.vazios.iter().map(|v| v.id.clone()).collect::<Vec<_>>());
                move |s, a, _, _| linha_de_soltar(s, &ordem, &a.id, &alvo, true, t.destaque)
            })
            .on_drop(cx.listener({
                let alvo = id.clone();
                move |this, a: &ArrastoVazio, _, cx| this.reordenar_vazio(&a.id, &alvo, cx)
            }))
            // soltar um projeto arrastado aqui o põe dentro
            .drag_over::<ArrastoSala>(move |s, _, _, _| s.bg(t.selecionado))
            .on_drop(cx.listener(move |this, a: &ArrastoSala, _, cx| this.mover_sala_para_vazio(a.id.clone(), Some(soltar.clone()), cx)))
            .child(
                div()
                    .id(SharedString::from(format!("vazio-seta:{id}")))
                    .absolute()
                    .left(px(4.))
                    .top(px(6.))
                    .size(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icone(if recolhido { "chevron-right" } else { "chevron-down" }).size(px(14.)).text_color(t.apagado)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .min_w_0()
                    .child(icone(if recolhido { "folder-closed" } else { "folder-open" }).flex_none().size(px(14.)).text_color(t.apagado))
                    .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.texto).truncate().child(v.nome.clone()))
                    // recolhido: a soma dos de dentro e o ponto piscando de quem espera você
                    .when(recolhido, |d| d.child(div().text_size(px(12.)).text_color(t.apagado).child(v.presentes().to_string())))
                    .when(esperando, |d| {
                        d.child(
                            div()
                                .id(SharedString::from(format!("vazio-espera:{id}")))
                                .debug_selector(|| format!("vazio-espera:{id}"))
                                .flex_none()
                                .ml(px(2.))
                                .size(px(7.))
                                .rounded_full()
                                .bg(t.st_esperando)
                                .with_animation(SharedString::from(format!("espera-vazio:{id}")), Animation::new(Duration::from_millis(1400)).repeat(), |d, delta| {
                                    let x = (delta * std::f32::consts::TAU).cos() * 0.5 + 0.5;
                                    d.opacity(0.35 + 0.65 * x)
                                }),
                        )
                    }),
            )
            // "Adicionar projeto aqui…": à direita, aparece com o mouse em cima
            .child(
                div()
                    .id(SharedString::from(format!("vazio-mais:{id}")))
                    .absolute()
                    .top(px(4.))
                    .right(px(4.))
                    .size(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.))
                    .opacity(0.)
                    .group_hover(grupo.clone(), |s| s.opacity(1.))
                    .hover(|d| d.bg(t.el_hover))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.adicionar_projeto_no_vazio(&mais, window, cx);
                    }))
                    .tooltip(crate::dica::dica(tr!("Adicionar projeto aqui…")))
                    .child(icone("plus").size(px(14.)).text_color(t.apagado)),
            );
        let corpo = if recolhido {
            None
        } else if v.filhos.is_empty() {
            let abrir = id.clone();
            Some(
                div()
                    .id(SharedString::from(format!("vazio-sem:{id}")))
                    .debug_selector(|| format!("vazio-sem:{id}"))
                    .pl(px(24.))
                    .pr(px(8.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(t.apagado)
                    .hover(|d| d.bg(t.hover))
                    .drag_over::<ArrastoSala>(move |s, _, _, _| s.bg(t.selecionado))
                    .on_drop(cx.listener(move |this, a: &ArrastoSala, _, cx| this.mover_sala_para_vazio(a.id.clone(), Some(soltar_marca.clone()), cx)))
                    .on_click(cx.listener(move |this, _, window, cx| this.adicionar_projeto_no_vazio(&abrir, window, cx)))
                    .child(tr!("Nenhum projeto. Clique para adicionar uma pasta, ou arraste um projeto para cá."))
                    .into_any_element(),
            )
        } else {
            let filhos: Vec<AnyElement> = v.filhos.iter().map(|f| self.sala(f, snap, agora, cx)).collect();
            Some(div().debug_selector(|| format!("vazio-dentro:{id}")).flex().flex_col().gap(px(6.)).pl(px(14.)).children(filhos).into_any_element())
        };
        div().flex().flex_col().child(cabecalho).children(corpo).into_any_element()
    }

    /// Os Guardados recolhidos. Antes de existirem (no arquivo), recolhidos é o normal e estar em `recolhidas` quer dizer
    /// que o usuário os abriu; depois, como os outros projetos vazios.
    pub(super) fn guardados_recolhidos(&self) -> bool {
        let existem = self.vazios.iter().any(|v| v.id == vz::GUARDADOS);
        self.recolhidas.contains(vz::GUARDADOS) == existem
    }

    /// Os Guardados, fixos embaixo da barra lateral como as seções do VS Code (Estrutura do Código, Linha do Tempo): o
    /// cabeçalho com a seta (o clique abre ou recolhe; soltar um projeto arrastado o guarda) e, abertos, os projetos de
    /// dentro, rolando à parte, em até metade da altura.
    pub(super) fn painel_guardados(&self, v: &VazioArvore, snap: &OfficeSnapshot, agora: i64, cx: &mut Context<Self>) -> AnyElement {
        let t = Tema::global(cx).clone();
        let recolhido = self.guardados_recolhidos();
        let esperando = recolhido && v.alguem_esperando();
        let g = vz::GUARDADOS;
        let cabecalho = div()
            .id(SharedString::from(format!("vazio:{g}")))
            .debug_selector(move || format!("vazio:{g}"))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.))
            .h(px(28.))
            .pl(px(8.))
            .pr(px(10.))
            .border_t_1()
            .border_color(t.linha)
            .hover(|d| d.bg(t.hover))
            .on_click(cx.listener(|this, ev: &gpui::ClickEvent, _, cx| {
                if ev.click_count() < 2 {
                    this.alternar_sala(vz::GUARDADOS);
                    cx.notify();
                }
            }))
            .on_mouse_down(gpui::MouseButton::Right, cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                this.menu_do_vazio(vz::GUARDADOS, f32::from(e.position.x), f32::from(e.position.y), cx);
            }))
            .drag_over::<ArrastoSala>(move |s, _, _, _| s.bg(t.selecionado))
            .on_drop(cx.listener(|this, a: &ArrastoSala, _, cx| this.mover_sala_para_vazio(a.id.clone(), Some(vz::GUARDADOS.into()), cx)))
            .tooltip(crate::dica::dica(tr!("Arraste projetos para cá para escondê-los")))
            .child(icone(if recolhido { "chevron-right" } else { "chevron-down" }).flex_none().size(px(14.)).text_color(t.apagado))
            .child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(v.nome.clone()))
            .when(esperando, |d| {
                d.child(
                    div()
                        .id(SharedString::from(format!("vazio-espera:{g}")))
                        .debug_selector(move || format!("vazio-espera:{g}"))
                        .flex_none()
                        .size(px(7.))
                        .rounded_full()
                        .bg(t.st_esperando)
                        .with_animation(SharedString::from(format!("espera-vazio:{g}")), Animation::new(Duration::from_millis(1400)).repeat(), |d, delta| {
                            let x = (delta * std::f32::consts::TAU).cos() * 0.5 + 0.5;
                            d.opacity(0.35 + 0.65 * x)
                        }),
                )
            })
            // quantos projetos estão guardados
            .when(!v.filhos.is_empty(), |d| d.child(div().debug_selector(|| "guardados-quantos".into()).flex_none().text_size(px(12.)).text_color(t.apagado).child(v.filhos.len().to_string())));
        let corpo = (!recolhido).then(|| {
            let dentro: AnyElement = if v.filhos.is_empty() {
                div()
                    .debug_selector(move || format!("vazio-sem:{g}"))
                    .px(px(12.))
                    .py(px(6.))
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(t.apagado)
                    .child(tr!("Arraste projetos para cá para escondê-los"))
                    .into_any_element()
            } else {
                let filhos: Vec<AnyElement> = v.filhos.iter().map(|f| self.sala(f, snap, agora, cx)).collect();
                div().debug_selector(move || format!("vazio-dentro:{g}")).flex().flex_col().gap(px(6.)).children(filhos).into_any_element()
            };
            div()
                .relative()
                .flex_shrink(1.)
                .min_h_0()
                .child(
                    div()
                        .id("guardados-lista")
                        .debug_selector(|| "guardados-lista".into())
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.guardados_rolagem)
                        .px(px(6.))
                        .pt(px(2.))
                        .pb(px(6.))
                        .drag_over::<ArrastoSala>(move |s, _, _, _| s.bg(t.selecionado))
                        .on_drop(cx.listener(|this, a: &ArrastoSala, _, cx| this.mover_sala_para_vazio(a.id.clone(), Some(vz::GUARDADOS.into()), cx)))
                        .child(dentro),
                )
                .child(div().absolute().inset_0().child(
                    gpui_kit::component::scroll::Scrollbar::vertical(&self.guardados_rolagem)
                        .id("guardados-barra")
                        .mode(gpui_kit::component::scroll::ScrollbarMode::Hover)
                        .viewport_from_layout(),
                ))
        });
        div()
            .debug_selector(|| "guardados".into())
            .flex_none()
            .flex()
            .flex_col()
            .max_h(gpui::relative(0.5))
            .child(cabecalho)
            .children(corpo)
            .into_any_element()
    }

    /// Botão direito (ou clique) num projeto vazio: Adicionar projeto aqui…, Clonar repositório aqui…, Recolher,
    /// Renomear…, Remover.
    pub(super) fn menu_do_vazio(&mut self, vazio_id: &str, x: f32, y: f32, cx: &mut Context<Self>) {
        if vazio_id != vz::GUARDADOS && !self.vazios.iter().any(|v| v.id == vazio_id) {
            return;
        }
        let recolhido = if vazio_id == vz::GUARDADOS { self.guardados_recolhidos() } else { self.recolhidas.contains(vazio_id) };
        let (id1, id2, id3, id4) = (vazio_id.to_string(), vazio_id.to_string(), vazio_id.to_string(), vazio_id.to_string());
        let id5 = vazio_id.to_string();
        // os Guardados: só abrir ou recolher
        if vazio_id == vz::GUARDADOS {
            let itens = vec![ItemMenu::novo(if recolhido { tr!("Mostrar os projetos") } else { tr!("Recolher") }, self.agir(move |p, _, cx| {
                p.alternar_sala(&id2);
                cx.notify();
            }))];
            self.abrir_menu(x, y, itens, cx);
            return;
        }
        let itens = vec![
            ItemMenu::novo(tr!("Adicionar projeto aqui…"), self.agir(move |p, w, cx| p.adicionar_projeto_no_vazio(&id1, w, cx))),
            // o clone entra neste projeto vazio (`principal/clonar.rs`)
            ItemMenu::novo(tr!("Clonar repositório aqui…"), self.agir(move |p, w, cx| p.abrir_clonar(Some(id5), w, cx))),
            ItemMenu::novo(if recolhido { tr!("Mostrar os projetos") } else { tr!("Recolher") }, self.agir(move |p, _, cx| {
                p.alternar_sala(&id2);
                cx.notify();
            })),
            ItemMenu::Sep,
            ItemMenu::novo(tr!("Renomear…"), self.agir(move |p, w, cx| p.abrir_renomear_vazio(&id3, x, y, w, cx))),
            ItemMenu::Sep,
            // os de dentro voltam ao primeiro nível e nada é apagado: sem pergunta
            ItemMenu::novo(tr!("Remover projeto vazio"), self.agir(move |p, _, cx| p.remover_vazio(&id4, cx))),
        ];
        self.abrir_menu(x, y, itens, cx);
    }

    /// No menu de um projeto: "Mover para …" (cada projeto vazio onde ele não está) e "Tirar do projeto vazio".
    pub(super) fn itens_vazio_da_sala(&self, sala_id: &str) -> Vec<ItemMenu> {
        let atual = vz::vazio_membro(&self.vazios, sala_id).map(|v| v.id.clone());
        let mut itens: Vec<ItemMenu> = self
            .vazios
            .iter()
            .filter(|v| atual.as_ref() != Some(&v.id))
            .filter(|v| v.id != vz::GUARDADOS)
            .map(|v| {
                let (sala, para) = (sala_id.to_string(), v.id.clone());
                ItemMenu::novo(trf!("Mover para {vazio}", vazio = v.nome), self.agir(move |p, _, cx| p.mover_sala_para_vazio(sala, Some(para), cx)))
            })
            .collect();
        // os Guardados por último (existam já ou não)
        if atual.as_deref() != Some(vz::GUARDADOS) {
            let sala = sala_id.to_string();
            itens.push(ItemMenu::novo(tr!("Mover para Guardados"), self.agir(move |p, _, cx| p.mover_sala_para_vazio(sala, Some(vz::GUARDADOS.into()), cx))));
        }
        if let Some(a) = &atual {
            let sala = sala_id.to_string();
            let rotulo = if a == vz::GUARDADOS { tr!("Tirar de Guardados") } else { tr!("Tirar do projeto vazio") };
            itens.push(ItemMenu::novo(rotulo, self.agir(move |p, _, cx| p.mover_sala_para_vazio(sala, None, cx))));
        }
        if !itens.is_empty() {
            itens.insert(0, ItemMenu::Sep);
        }
        itens
    }

    /// "Adicionar projeto vazio…": o campo do nome (o mesmo do Renomear), no ponto do clique.
    pub(super) fn abrir_novo_vazio(&mut self, x: f32, y: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.abrir_renomear(AlvoNome::NovoVazio, String::new(), String::new(), tm!("Novo projeto vazio"), tr!("Enter cria · Esc cancela").into(), x, y, window, cx);
    }

    pub(super) fn abrir_renomear_vazio(&mut self, vazio_id: &str, x: f32, y: f32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(v) = self.vazios.iter().find(|v| v.id == vazio_id) else { return };
        let nome = v.nome.clone();
        self.abrir_renomear(AlvoNome::Vazio(vazio_id.to_string()), nome.clone(), nome, tm!("Renomear projeto vazio"), tr!("Enter salva · Esc cancela").into(), x, y, window, cx);
    }

    /// Enter no campo do nome: cria (`vazio` = None) ou renomeia. Criar sem nome só fecha; renomear para vazio não vale.
    pub(super) fn confirmar_nome_vazio(&mut self, vazio: Option<String>, nome: &str, cx: &mut Context<Self>) -> Result<(), String> {
        match vazio {
            None => {
                if vz::criar(&mut self.vazios, nome, crate::escritorio::agora_ms()).is_some() {
                    self.gravar_vazios(cx);
                }
            }
            Some(id) => {
                if self.vazios.iter().any(|v| v.id == id && v.nome == vz::limpar_nome(nome)) {
                    return Ok(());
                }
                if !vz::renomear(&mut self.vazios, &id, nome) {
                    return Err(tr!("Não deu: o projeto vazio precisa de um nome").into());
                }
                self.gravar_vazios(cx);
            }
        }
        cx.notify();
        Ok(())
    }

    /// "Adicionar projeto aqui…": o seletor de pastas do sistema (qualquer pasta); a escolhida vira projeto fixo e
    /// aparece dentro do projeto vazio (que abre). Cancelar não muda nada.
    pub(super) fn adicionar_projeto_no_vazio(&mut self, vazio_id: &str, _window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let vazio_id = vazio_id.to_string();
        let escolha = cx.prompt_for_paths(gpui::PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(tr!("Adicionar").into()) });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(pastas))) = escolha.await else { return };
            let Some(pasta) = pastas.into_iter().next() else { return };
            let _ = this.update(cx, |p: &mut Principal, cx| {
                let pasta = pasta_escolhida(&pasta);
                let id = nucleo::modelo::salas::normalize_cwd(&pasta);
                if !p.vazios.iter().any(|v| v.id == vazio_id) {
                    return;
                }
                vz::mover_sala(&mut p.vazios, &id, Some(&vazio_id));
                p.recolhidas.remove(&vazio_id);
                p.gravar_vazios(cx);
                p.gravar_interface();
                p.fixar_pasta(pasta, true, cx);
            });
        })
        .detach();
    }

    /// Põe o projeto no projeto vazio `para` (que abre) ou, com `None`, o tira (volta ao primeiro nível, ou para dentro
    /// da mãe pela pasta).
    pub(super) fn mover_sala_para_vazio(&mut self, sala_id: String, para: Option<String>, cx: &mut Context<Self>) {
        // os Guardados nascem com o primeiro projeto posto neles, recolhidos
        let guardar = para.as_deref() == Some(vz::GUARDADOS);
        if guardar && !self.vazios.iter().any(|v| v.id == vz::GUARDADOS) {
            // como estavam à vista: recolhidos (o normal) ou abertos, se o usuário abriu antes de existirem
            let recolhidos = self.guardados_recolhidos();
            self.vazios.push(vz::Vazio { id: vz::GUARDADOS.into(), nome: "Guardados".into(), salas: Vec::new() });
            if recolhidos {
                self.recolhidas.insert(vz::GUARDADOS.into());
            } else {
                self.recolhidas.remove(vz::GUARDADOS);
            }
        }
        if !vz::mover_sala(&mut self.vazios, &sala_id, para.as_deref()) {
            return;
        }
        // guardar esconde: os Guardados não abrem (os outros projetos vazios abrem para mostrar o que entrou)
        if let Some(v) = para.as_ref().filter(|_| !guardar) {
            self.recolhidas.remove(v);
        }
        self.gravar_vazios(cx);
        self.gravar_interface();
        cx.notify();
    }

    /// Remover o projeto vazio: os de dentro voltam ao primeiro nível; nada é apagado do disco nem das salas.
    pub(super) fn remover_vazio(&mut self, vazio_id: &str, cx: &mut Context<Self>) {
        if vz::remover(&mut self.vazios, vazio_id).is_none() {
            return;
        }
        if self.recolhidas.remove(vazio_id) {
            self.gravar_interface();
        }
        self.gravar_vazios(cx);
        cx.notify();
    }
}
