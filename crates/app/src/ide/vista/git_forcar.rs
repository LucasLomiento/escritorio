//! O "…" do topo do painel do git (Push forçado…, Remotos…), o push forçado com `--force-with-lease` (sempre com
//! confirmação; na branch padrão, com uma segunda) e apagar a branch do remoto pelo menu da branch. Tudo pelo clique.

use super::*;
use crate::ide::git_acoes::Falha;
use crate::ide::git_remotos as gr;

/// O fim do push forçado: feito, ou parou antes porque a branch é a padrão (falta a segunda confirmação).
enum Forcado {
    Feito,
    Padrao,
}

impl Ide {
    /// O botão "…" do topo (ao lado do de sincronizar).
    pub(super) fn botao_mais_topo_el(&self, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("git-mais-topo")
            .debug_selector(|| "git-mais-topo".into())
            .flex_none()
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .bg(t.el_fundo)
            .hover(|d| d.bg(t.el_hover))
            .tooltip(crate::dica::dica(tr!("Mais ações do git")))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                    this.menu_topo_git(f32::from(ev.position.x), f32::from(ev.position.y), cx);
                    cx.stop_propagation();
                }),
            )
            .child(svg().path("icons/ellipsis.svg").size(px(14.)).text_color(t.apagado))
            .into_any_element()
    }

    /// O menu do "…" do topo: Push forçado… e Remotos….
    pub(super) fn menu_topo_git(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let fraca = cx.entity().downgrade();
        let (f1, f2) = (fraca.clone(), fraca);
        let ocupado = self.gp.ocupado.is_some();
        let com_upstream = self.git.as_ref().is_some_and(|g| g.branch.is_some()) && self.gp.info.as_ref().is_some_and(|i| i.remoto_da_branch.as_ref().is_some_and(|(r, _)| r != "."));
        self.menu = Some(Menu::novo(
            x,
            y,
            vec![
                ItemMenu::novo(tr!("Push forçado (--force-with-lease)…"), move |_, cx| {
                    let _ = f1.update(cx, |ide: &mut Ide, cx| ide.pedir_push_forcado(cx));
                })
                .desativado(ocupado || !com_upstream)
                .dica((!com_upstream).then(|| tr!("A branch ainda não foi publicada.").to_string())),
                ItemMenu::novo(tr!("Remotos…"), move |_, cx| {
                    let _ = f2.update(cx, |ide: &mut Ide, cx| ide.abrir_remotos(cx));
                }),
            ],
        ));
        cx.notify();
    }

    /// A branch daqui e a do remoto andaram cada uma para um lado (o push comum é recusado; o forçado sobrescreve).
    pub(super) fn divergiu(&self, saida: &str) -> bool {
        saida.contains("non-fast-forward") || self.git.as_ref().is_some_and(|g| g.a_frente.unwrap_or(0) > 0 && g.atras.unwrap_or(0) > 0)
    }

    /// Push forçado: a confirmação forte; na branch padrão, mais uma.
    pub(super) fn pedir_push_forcado(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        let (Some(_), Some((remoto, merge))) = (self.git.as_ref().and_then(|g| g.branch.clone()), self.gp.info.as_ref().and_then(|i| i.remoto_da_branch.clone())) else {
            self.aviso(tr!("A branch ainda não foi publicada.").into());
            cx.notify();
            return;
        };
        let destino = format!("{remoto}/{}", gr::nome_no_remoto(&merge));
        let atras = self.git.as_ref().and_then(|g| g.atras).unwrap_or(0);
        let mut texto = tr!("O que está no remoto e não está aqui é substituído pelo que está aqui. Com --force-with-lease, se alguém enviou algo depois da sua última busca, o push é recusado e nada se perde. Não dá para desfazer daqui.").to_string();
        if atras > 0 {
            texto = format!("{} {}", trn!(atras as usize, "{n} commit do remoto deixa de estar na branch.", "{n} commits do remoto deixam de estar na branch."), texto);
        }
        self.confirmacao = Some(Confirmacao {
            titulo: trf!("Push forçado para {destino}?", destino),
            texto,
            botao: tr!("Forçar o push").into(),
            acao: Rc::new(|ide, cx| ide.push_forcado(false, cx)),
            outra: None,
            nao_perguntar: None,
            neutro: false,
        });
        cx.notify();
    }

    /// Roda o push forçado; sem `confirmado`, para antes na branch padrão e pergunta de novo.
    fn push_forcado(&mut self, confirmado: bool, cx: &mut Context<Self>) {
        let Some(info) = self.gp.info.clone() else { return };
        let branch = self.git.as_ref().and_then(|g| g.branch.clone()).unwrap_or_default();
        self.operar(
            tr!("Push forçado…").into(),
            move |raiz| {
                if !confirmado {
                    let (remoto, merge) = info.remoto_da_branch.clone().unwrap_or_default();
                    if gr::eh_branch_padrao(raiz, Some(&remoto), gr::nome_no_remoto(&merge)) || gr::eh_branch_padrao(raiz, None, &branch) {
                        return Ok(Forcado::Padrao);
                    }
                }
                gr::push_forcado(raiz, &info).map(|_| Forcado::Feito)
            },
            |ide, r: Result<Forcado, Falha>, cx| match r {
                Ok(Forcado::Feito) => ide.nota(tr!("Push forçado feito.").into()),
                Ok(Forcado::Padrao) => {
                    let b = ide.git.as_ref().and_then(|g| g.branch.clone()).unwrap_or_default();
                    ide.confirmacao = Some(Confirmacao {
                        titulo: trf!("{branch} é a branch padrão do repositório. Forçar o push mesmo assim?", branch = b),
                        texto: tr!("Reescrever a branch padrão muda o histórico de todo mundo que trabalha nela. Em geral, o certo é fazer pull e push comum.").into(),
                        botao: tr!("Forçar mesmo assim").into(),
                        acao: Rc::new(|ide, cx| ide.push_forcado(true, cx)),
                        outra: None,
                        nao_perguntar: None,
                        neutro: false,
                    });
                    cx.notify();
                }
                Err(e) => ide.mostrar_falha(e),
            },
            cx,
        );
    }

    /// No menu de uma branch do seletor: apagar a do remoto (a própria, se é do remoto; a que ela acompanha, se é local).
    pub(super) fn itens_branch_remota(&self, b: &crate::ide::git_acoes::BranchRef, cx: &mut Context<Self>) -> Vec<ItemMenu> {
        let remotos = self.gp.info.as_ref().map(|i| i.remotos.clone()).unwrap_or_default();
        let alvo = if b.remota { Some(b.nome.clone()) } else { b.upstream.clone() };
        let Some((remoto, branch)) = alvo.and_then(|n| gr::separar_remota(&n, &remotos)) else { return Vec::new() };
        let rotulo = if b.remota { tr!("Apagar do remoto…").to_string() } else { trf!("Apagar a do remoto ({remoto}/{branch})…", remoto, branch) };
        let fraca = cx.entity().downgrade();
        let ocupado = self.gp.ocupado.is_some();
        vec![ItemMenu::novo(rotulo, move |_, cx| {
            let _ = fraca.update(cx, |ide: &mut Ide, cx| ide.pedir_apagar_branch_remota(remoto.clone(), branch.clone(), cx));
        })
        .desativado(ocupado)]
    }

    pub(super) fn pedir_apagar_branch_remota(&mut self, remoto: String, branch: String, cx: &mut Context<Self>) {
        self.gp.seletor = false;
        self.menu = None;
        let (r2, b2) = (remoto.clone(), branch.clone());
        self.confirmacao = Some(Confirmacao {
            titulo: trf!("Apagar {branch} do remoto {remoto}?", branch, remoto),
            texto: tr!("A branch some do remoto para todo mundo (git push --delete). A local, se houver, fica.").into(),
            botao: tr!("Apagar do remoto").into(),
            acao: Rc::new(move |ide, cx| {
                let (r, b) = (r2.clone(), b2.clone());
                let rotulo = trf!("Apagando {branch} do remoto…", branch = b.clone());
                let nome = format!("{r}/{b}");
                ide.operar(
                    rotulo,
                    move |raiz| gr::apagar_branch_remota(raiz, &r, &b),
                    move |ide, res, _| match res {
                        Ok(()) => ide.nota(trf!("{nome} apagada do remoto.", nome)),
                        Err(e) => ide.mostrar_falha(e),
                    },
                    cx,
                );
            }),
            outra: None,
            nao_perguntar: None,
            neutro: false,
        });
        cx.notify();
    }
}
