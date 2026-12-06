//! Os terminais comuns divididos lado a lado no painel de baixo, como o "Split Terminal" do VS Code: o botão ao lado do
//! "+", o "Dividir" no botão direito da aba e o Ctrl+Shift+5 abrem outro terminal na pasta do ativo, ao lado dele, na
//! mesma aba; a divisória entre eles muda a largura; o clique num deles o faz ativo (o teclado vai para ele); fechar um
//! deixa os outros. E a faixa das abas do painel, que rola de lado com a aba ativa à vista. A lógica (os grupos, as
//! larguras) fica em `painel.rs`.

use super::*;
use crate::painel::{self, Aba, ArrastoDivisoria};

impl Conversa {
    /// Tira o terminal do grupo dele (se estava num): saindo o primeiro, a aba passa a ser do vizinho; o ativo do grupo
    /// passa ao vizinho.
    pub(super) fn tirar_do_grupo(&mut self, id: &str) {
        if let Some(s) = painel::tirar(&mut self.divisoes, id)
            && let Some(n) = s.nova_cabeca
        {
            painel::trocar_aba(&mut self.painel, &Aba::Shell(id.to_string()), Aba::Shell(n));
        }
    }

    /// Mostra a aba do terminal: dividida, todos os terminais dela, com o ativo do grupo à vista (o teclado nele).
    pub(super) fn mostrar_aba_de_shell(&mut self, id: &str, cx: &mut Context<Self>) {
        let (terminais, alvo) = match painel::grupo_de(&self.divisoes, id) {
            // a aba (o primeiro) leva ao ativo; um terminal do grupo, a ele mesmo
            Some(g) if g.cabeca() == id => (g.terminais.clone(), g.ativo().to_string()),
            Some(g) => (g.terminais.clone(), id.to_string()),
            None => (vec![id.to_string()], id.to_string()),
        };
        for t in &terminais {
            self.garantir_vista_do_shell(t, cx);
        }
        // sem a vista dele (ainda não voltou), outro do grupo
        let alvo = Some(alvo).filter(|a| self.shells.iter().any(|s| s.id == *a)).or_else(|| terminais.into_iter().find(|t| self.shells.iter().any(|s| s.id == *t)));
        if let Some(a) = alvo {
            self.marcar_ativo(&a);
            self.focar_pendente = true;
        }
    }

    /// O terminal fica ativo (à vista e, no grupo, o marcado).
    fn marcar_ativo(&mut self, id: &str) {
        self.shell_atual = Some(id.to_string());
        if let Some(d) = self.divisoes.iter_mut().find(|d| d.terminais.iter().any(|t| t == id)) {
            d.ativo = id.to_string();
        }
    }

    /// Fecha um terminal: num grupo, só ele (o vizinho fica ativo; o último que sobra volta a ser uma aba comum); fora de
    /// um grupo, a aba dele.
    pub(super) fn fechar_terminal(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(vizinho) = painel::grupo_de(&self.divisoes, id).filter(|_| self.encaixada()).map(|g| {
            let i = g.terminais.iter().position(|t| t == id).unwrap_or(0);
            g.terminais[if i > 0 { i - 1 } else { 1 }].clone()
        }) else {
            self.fechar_aba(Aba::Shell(id.to_string()), window, cx);
            return;
        };
        let estava = self.shell_atual.as_deref() == Some(id);
        self.encerrar_shell(id, cx);
        if estava {
            self.mostrar_aba_de_shell(&vizinho, cx);
        }
        self.avisar_mudanca(cx);
        cx.notify();
    }

    /// O "×" e o botão do meio na aba de um terminal: numa aba dividida, fecham o terminal ativo dela; senão, a aba.
    pub(super) fn fechar_terminal_da_aba(&mut self, cabeca: &str, window: &mut Window, cx: &mut Context<Self>) {
        let alvo = painel::grupo_de(&self.divisoes, cabeca).map(|g| g.ativo().to_string()).unwrap_or_else(|| cabeca.to_string());
        self.fechar_terminal(&alvo, window, cx);
    }

    /// Encerra todos os terminais da aba (o grupo todo, se dividida).
    pub(super) fn encerrar_aba_de_shell(&mut self, cabeca: &str, cx: &mut Context<Self>) {
        for t in painel::terminais_da_aba(&self.divisoes, cabeca) {
            self.encerrar_shell(&t, cx);
        }
    }

    /// O terminal ativo do painel, se dá para dividir (um terminal comum à vista, com a tela; as sessões do Claude não
    /// se dividem).
    pub fn shell_para_dividir(&self) -> Option<String> {
        self.shell_visto().filter(|_| self.encaixada() && self.fora.is_none()).map(|s| s.id.clone())
    }

    /// "Dividir": outro terminal ao lado do ativo, na pasta dele (e com a conta dele), na mesma aba. `false`: não há
    /// terminal comum à vista.
    pub fn dividir(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.shell_para_dividir() else { return false };
        let pty = self.escritorio.as_ref().and_then(|e| e.read(cx).snapshot.ptys.iter().find(|p| p.id == id).cloned());
        let cwd = pty.as_ref().map(|p| p.cwd.clone()).filter(|c| !c.is_empty()).or_else(|| self.shells.iter().find(|s| s.id == id).map(|s| s.cwd.clone())).unwrap_or_else(nucleo::caminhos::casa);
        let conta = pty.map(|p| p.account).filter(|a| !a.is_empty());
        // com o mesmo shell do ativo (o escolhido na setinha do "+")
        let programa = self.shells.iter().find(|s| s.id == id).and_then(|s| s.programa.clone());
        self.novo_shell_em(cwd, conta, programa, Extra { dividir: Some(id), ..Default::default() }, cx);
        true
    }

    /// A divisória arrastada: as larguras dos dois vizinhos mudam (a área toda vem do evento, sem as margens e as
    /// divisórias). O pty de cada um muda de tamanho sozinho, no desenho seguinte (a vista avisa a grade nova).
    fn arrastar_divisoria(&mut self, ev: &gpui::DragMoveEvent<ArrastoDivisoria>, cx: &mut Context<Self>) {
        let Some((cabeca, i, x0, l0)) = self.pegada_divisoria.clone() else { return };
        let total = f32::from(ev.bounds.size.width) - MARGEM_ESQ - MARGEM_DIR - (l0.len().saturating_sub(1)) as f32 * painel::LARGURA_DIVISORIA;
        let novas = painel::arrastar_divisoria(&l0, i, f32::from(ev.event.position.x) - x0, total);
        if let Some(d) = self.divisoes.iter_mut().find(|d| d.cabeca() == cabeca)
            && d.larguras != novas
        {
            d.larguras = novas;
            cx.notify();
        }
    }

    /// No começo de cada desenho: o arrasto da divisória acabou (as larguras ficam guardadas) e a faixa das abas rola
    /// até a ativa quando ela muda ou a faixa muda de largura (como as abas do editor).
    pub(super) fn arrumar_divisao_e_faixa(&mut self, cx: &mut Context<Self>) {
        if !cx.has_active_drag() && self.pegada_divisoria.take().is_some() {
            self.avisar_mudanca(cx);
        }
        if !self.encaixada() {
            return;
        }
        let ativa = self.aba_ativa();
        let largura = f32::from(self.rolagem_faixa.bounds().size.width);
        let mudou = (largura - self.largura_faixa).abs() > 0.5;
        self.largura_faixa = largura;
        if (mudou || ativa != self.faixa_rolada)
            && let Some(p) = ativa.as_ref().and_then(|a| self.abas_visiveis(cx).iter().position(|x| x == a))
        {
            self.rolagem_faixa.scroll_to_item(p);
        }
        self.faixa_rolada = ativa;
    }

    /// O terminal comum à vista, no lugar da conversa: um só ou, na aba dividida, todos lado a lado com as divisórias
    /// entre eles e o ativo marcado.
    pub(super) fn area_dos_shells(&self, t: &Tema, c: &CoresTerm, cx: &mut Context<Self>) -> Option<AnyElement> {
        let atual = self.shell_atual.clone()?;
        // na aba do editor, o terminal ocupa a aba toda (sem a barra nem a faixa da pasta)
        let topo = if self.so_terminal { 0. } else { 73. };
        let caixa = div().absolute().top(px(topo)).bottom_0().left_0().right_0().pt(px(10.)).pr(px(MARGEM_DIR)).pb(px(6.)).pl(px(MARGEM_ESQ)).rounded_b(px(8.)).bg(c.fundo);
        let Some(g) = painel::grupo_de(&self.divisoes, &atual).filter(|_| self.encaixada()) else {
            let s = self.shell_visto()?;
            let (id, vista) = (s.id.clone(), s.vista.clone());
            return Some(caixa.flex().flex_col().children(self.linha_restaurada(&id, t, cx)).child(div().relative().flex_1().min_h_0().child(vista)).into_any_element());
        };
        let cabeca = g.cabeca().to_string();
        let mut filhos: Vec<AnyElement> = Vec::new();
        for (i, (id, frac)) in g.terminais.iter().zip(&g.larguras).enumerate() {
            if i > 0 {
                filhos.push(self.divisoria(&cabeca, i - 1, &g.larguras, t, cx));
            }
            let vista = self.shells.iter().find(|s| s.id == *id).map(|s| s.vista.clone());
            let ativo = *id == atual;
            let id2 = id.clone();
            let seletor = format!("painel-terminal:{id}");
            filhos.push(
                div()
                    .id(SharedString::from(format!("terminal-dividido:{id}")))
                    .debug_selector(move || seletor)
                    .relative()
                    .h_full()
                    .min_w_0()
                    .flex_basis(px(0.))
                    .flex_grow(*frac)
                    // o clique (antes de chegar ao terminal, que pega o teclado) faz dele o ativo
                    .capture_any_mouse_down(cx.listener(move |this, _, _, cx| {
                        if this.shell_atual.as_deref() != Some(id2.as_str()) {
                            this.marcar_ativo(&id2);
                            this.focar_pendente = true;
                            cx.notify();
                        }
                    }))
                    // o ativo: uma risca em cima, como a aba ativa do grupo do editor em foco
                    .when(ativo, |d| d.child(div().absolute().top(px(-7.)).left_0().right_0().h(px(2.)).bg(t.foco)))
                    .when(!ativo, |d| d.opacity(0.85))
                    .flex()
                    .flex_col()
                    .children(self.linha_restaurada(id, t, cx))
                    .child(div().relative().flex_1().min_h_0().children(vista))
                    .into_any_element(),
            );
        }
        Some(
            caixa
                .flex()
                .flex_row()
                .on_drag_move(cx.listener(|this, ev: &gpui::DragMoveEvent<ArrastoDivisoria>, _, cx| this.arrastar_divisoria(ev, cx)))
                .children(filhos)
                .into_any_element(),
        )
    }

    /// A divisória `i` (entre o terminal `i` e o `i + 1`): uma linha fina com uma faixa mais larga que pega o mouse.
    fn divisoria(&self, cabeca: &str, i: usize, larguras: &[f32], t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let seletor = format!("painel-divisoria:{i}");
        let arrastando = self.pegada_divisoria.as_ref().is_some_and(|(c, j, ..)| c == cabeca && *j == i);
        let (cabeca, larguras) = (cabeca.to_string(), larguras.to_vec());
        let fraca = cx.entity().downgrade();
        div()
            .id(SharedString::from(format!("divisoria:{cabeca}:{i}")))
            .debug_selector(move || seletor)
            .flex_none()
            .w(px(painel::LARGURA_DIVISORIA))
            .h_full()
            .flex()
            .justify_center()
            .cursor(gpui::CursorStyle::ResizeLeftRight)
            .group("divisoria")
            .child(div().w(px(1.)).h_full().bg(if arrastando { t.foco } else { t.linha }).group_hover("divisoria", |d| d.bg(t.foco)))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                    this.x_apertou = f32::from(e.position.x);
                    cx.stop_propagation();
                }),
            )
            // o arrasto parte de onde o botão desceu, com as larguras de então
            .on_drag(ArrastoDivisoria, move |_, _, _, cx| {
                let (cabeca, larguras) = (cabeca.clone(), larguras.clone());
                let _ = fraca.update(cx, |c: &mut Conversa, cx| {
                    c.pegada_divisoria = Some((cabeca, i, c.x_apertou, larguras));
                    cx.notify();
                });
                cx.new(|_| Nada)
            })
            .into_any_element()
    }

    /// Para os testes: o terminal ativo e a grade (colunas, linhas) de cada terminal da aba dele.
    #[cfg(test)]
    pub fn shell_ativo(&self) -> Option<String> {
        self.shell_atual.clone()
    }

    #[cfg(test)]
    pub fn vista_do_shell(&self, id: &str) -> Option<Entity<TerminalView>> {
        self.shells.iter().find(|s| s.id == id).map(|s| s.vista.clone())
    }

    #[cfg(test)]
    pub fn grade_do_shell(&self, id: &str, cx: &App) -> Option<(u16, u16)> {
        self.shells.iter().find(|s| s.id == id).map(|s| s.vista.read(cx).tamanho())
    }
}

/// As margens da área do terminal (a da esquerda maior, como a do texto da conversa).
const MARGEM_ESQ: f32 = 16.;
const MARGEM_DIR: f32 = 6.;
