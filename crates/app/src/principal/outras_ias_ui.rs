//! As sessões de outras IAs e o que o cabeçalho de um projeto na barra lateral oferece: o "+" (Nova conversa: o Claude
//! Code na pasta do projeto, como o Nova sessão) e o "⋯" (o mesmo menu do botão direito), com Nova conversa, Nova
//! sessão com o ChatGPT, o Gemini ou o Nemotron (só as prontas: o programa da IA achado e, no Nemotron, a variável da
//! chave), Abrir na IDE, Abrir pasta no Explorador de Arquivos, Abrir terminal na pasta, Git (só num repositório),
//! Copiar caminho e, depois, os itens de sempre do projeto (recolher, renomear, grupos, fixar...).
//!
//! A sessão de outra IA abre só no terminal (o programa dela no lugar do Claude Code; ver `sessoes` e `ponte-ias`), e
//! a janela da conversa vai até ela, como uma sessão nova do Claude.

use super::*;
use crate::menu::{ItemMenu, Simbolo};
use crate::outras_ias::cor_do_claude;
use ponte_ias::Ia;

/// A pasta (ou uma de cima dela) é um repositório git? (O `.git` pode ser uma pasta ou, num worktree, um arquivo.)
pub(super) fn e_repositorio(pasta: &std::path::Path) -> bool {
    pasta.ancestors().any(|p| p.join(".git").exists())
}

/// O que se pediu para abrir numa sala (os testes não têm sessões: fica anotado aqui).
#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PedidoDeSessao {
    pub sala: String,
    /// `None`: o Claude Code; senão, a IA (`chatgpt`, `gemini`, `nemotron`).
    pub ia: Option<String>,
}

impl Principal {
    /// O "+" do cabeçalho do projeto e o "Nova conversa" do menu: o Claude Code numa sessão nova na pasta do projeto.
    pub(super) fn nova_conversa_na_sala(&mut self, sala_id: String, cx: &mut Context<Self>) {
        #[cfg(test)]
        self.sessoes_pedidas_no_teste.push(PedidoDeSessao { sala: sala_id.clone(), ia: None });
        self.sessao_na_sala(sala_id, false, cx);
    }

    /// "Nova sessão com o ChatGPT" (e as outras): o programa da IA num terminal, na pasta do projeto. Abre e mostra
    /// a janela da conversa nela; o erro (o programa sumiu, a pasta não existe) aparece no painel do projeto.
    pub(super) fn sessao_de_outra_ia_na_sala(&mut self, sala_id: String, ia: Ia, cx: &mut Context<Self>) {
        #[cfg(test)]
        self.sessoes_pedidas_no_teste.push(PedidoDeSessao { sala: sala_id.clone(), ia: Some(ia.chave().to_string()) });
        let (snap, s) = {
            let e = self.escritorio.read(cx);
            (e.snapshot.clone(), e.sessoes())
        };
        let Some(s) = s else {
            self.erro_sala = Some(tr!("As sessões só abrem com o app lendo o ~/.claude (sem os modos de desenvolvimento).").into());
            cx.notify();
            return;
        };
        let Some(sala) = snap.rooms.iter().find(|r| r.id == sala_id) else { return };
        let (caminho, conta) = (sala.path.clone(), sala.account.clone());
        self.erro_sala = None;
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { s.criar_outra_ia(&caminho, conta.as_deref(), ia.chave(), None, None) }).await;
            let _ = this.update(cx, |p: &mut Principal, cx| {
                match r {
                    Ok(pty) => {
                        p.selecionado = Some(pty.agent_id.clone());
                        p.gaveta_sala = None;
                        p.abrir_conversa(cx);
                    }
                    Err(e) => {
                        p.erro_sala = Some(trf!("{ia} não abriu: {erro}", ia = ia.nome(), erro = e.mensagem));
                        p.avisar(trf!("{ia} não abriu: {erro}", ia = ia.nome(), erro = e.mensagem), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A IA escolhida para o botão "Nova sessão" do painel do projeto, se ainda está pronta (senão, o Claude Code).
    pub(super) fn ia_escolhida(&self) -> Option<Ia> {
        self.ia_da_nova_sessao.filter(|ia| crate::outras_ias::sessoes_prontas().contains(ia))
    }

    /// O botão "Nova sessão" do painel do projeto: uma sessão nova na pasta com a IA escolhida (o Claude Code, por
    /// padrão).
    pub(super) fn nova_sessao_escolhida(&mut self, sala_id: String, cx: &mut Context<Self>) {
        match self.ia_escolhida() {
            Some(ia) => self.sessao_de_outra_ia_na_sala(sala_id, ia, cx),
            None => self.nova_conversa_na_sala(sala_id, cx),
        }
    }

    /// A setinha do "Nova sessão": o menu que só troca a IA do botão (o Claude Code e as prontas; a escolhida com ✓).
    pub(super) fn escolher_ia_da_nova_sessao(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let atual = self.ia_escolhida();
        let marca = |sim: bool| if sim { "✓" } else { "" };
        let mut itens = vec![
            ItemMenu::novo("Claude Code", self.agir(|p, _, cx| p.trocar_ia_da_nova_sessao(None, cx)))
                .simbolo(Simbolo::Cor(cor_do_claude()))
                .atalho(marca(atual.is_none()))
                .dica(Some(tr!("O Claude Code numa sessão nova na pasta do projeto").into())),
        ];
        for ia in crate::outras_ias::sessoes_prontas() {
            let cor = crate::tema::cor(ponte_ias::sessao::cor(ia)).unwrap_or_else(cor_do_claude);
            itens.push(
                ItemMenu::novo(ia.nome(), self.agir(move |p, _, cx| p.trocar_ia_da_nova_sessao(Some(ia), cx)))
                    .simbolo(Simbolo::Cor(cor))
                    .atalho(marca(atual == Some(ia)))
                    .dica(Some(trf!("O programa do {ia} no terminal, na pasta do projeto (no lugar do Claude Code)", ia = ia.nome()))),
            );
        }
        self.abrir_menu(x, y, itens, cx);
    }

    fn trocar_ia_da_nova_sessao(&mut self, ia: Option<Ia>, cx: &mut Context<Self>) {
        self.ia_da_nova_sessao = ia;
        cx.notify();
    }

    /// Os itens de abrir sessão de um projeto: Nova conversa (o Claude Code) e Nova sessão com cada IA pronta.
    pub(super) fn itens_de_sessao(&self, sala_id: &str) -> Vec<ItemMenu> {
        let id = sala_id.to_string();
        let mut itens = vec![ItemMenu::novo(tr!("Nova conversa"), self.agir(move |p, _, cx| p.nova_conversa_na_sala(id, cx))).dica(Some(tr!("O Claude Code numa sessão nova na pasta do projeto").into()))];
        for ia in crate::outras_ias::sessoes_prontas() {
            let id = sala_id.to_string();
            itens.push(
                ItemMenu::novo(trf!("Nova sessão com {ia}", ia = ia.nome()), self.agir(move |p, _, cx| p.sessao_de_outra_ia_na_sala(id, ia, cx)))
                    .dica(Some(trf!("O programa do {ia} no terminal, na pasta do projeto (no lugar do Claude Code)", ia = ia.nome()))),
            );
        }
        itens
    }

    /// Os itens da pasta de um projeto: Abrir na IDE, Abrir pasta no Explorador de Arquivos (no Linux, no gerenciador de
    /// arquivos), Abrir terminal na pasta (o do sistema), Git (só num repositório) e Copiar caminho.
    pub(super) fn itens_da_pasta(&self, sala: &nucleo::tipos::RoomInfo) -> Vec<ItemMenu> {
        let (id1, id2) = (sala.id.clone(), sala.id.clone());
        let (caminho1, caminho2, caminho3) = (sala.path.clone(), sala.path.clone(), sala.path.clone());
        let mut itens = vec![
            ItemMenu::novo(tr!("Abrir na IDE"), self.agir(move |p, _, cx| {
                p.abrir_sala(&id1, cx);
                if let Some((_, ide)) = &p.ide {
                    ide.update(cx, |i, cx| i.mostrar_arquivos(cx));
                }
                cx.notify();
            })),
            ItemMenu::novo(if cfg!(windows) { tr!("Abrir pasta no Explorador de Arquivos") } else { tr!("Abrir pasta no gerenciador de arquivos") }, self.agir(move |_, _, _| {
                terminal::links::abrir_no_sistema_em_fundo(std::ffi::OsString::from(&caminho1));
            })),
            // o terminal do sistema (fora do Office, sem o Claude Code), como o botão da barra da sessão
            ItemMenu::novo(tr!("Abrir terminal na pasta"), self.agir(move |p, _, cx| {
                if let Err(e) = crate::terminal_externo::abrir(&caminho2) {
                    p.avisar(e, cx);
                }
            })),
        ];
        if e_repositorio(std::path::Path::new(&sala.path)) {
            itens.push(ItemMenu::novo(tr!("Git"), self.agir(move |p, _, cx| {
                p.abrir_sala(&id2, cx);
                if let Some((_, ide)) = &p.ide {
                    ide.update(cx, |i, cx| i.abrir_git(cx));
                }
                cx.notify();
            })));
        }
        itens.push(ItemMenu::novo(tr!("Copiar caminho"), self.agir(move |p, _, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(caminho3));
            p.avisar(tr!("Caminho copiado.").into(), cx);
        })));
        itens
    }
}
