//! Onde fica cada sessão do Claude, como no VS Code: numa aba da área dos editores (várias, cada uma no grupo e na
//! posição dela, lembradas por sala com as abas da IDE), numa aba do painel de baixo ou na janela solta por cima da
//! IDE. Uma sessão fica num lugar só: abrir um agente que já está em
//! algum lugar o traz para a frente ali; senão ele abre no lugar das Configurações (`lugarConversa`). "Mover para" e
//! o arrastar levam a sessão de um lugar para outro. Ctrl+J e Ctrl+` abrem e fecham só o painel.

use super::*;
use crate::conversa::Conversa;
use crate::painel::Aba;
use std::rc::Rc;

/// Uma conversa (a vista de uma sessão) para um lugar: o painel de baixo, a janela solta ou uma aba do editor. Os
/// pedidos de dentro dela (abrir outro agente, mudar de lugar, fechar, separar) voltam para a principal, depois do
/// update dela.
pub(super) fn criar_conversa(lugar: Lugar, escritorio: Entity<Escritorio>, eu: gpui::WeakEntity<Principal>, cx: &mut gpui::App) -> Entity<Conversa> {
    cx.new(|cx| {
        let mut c = Conversa::nova();
        c.ligar_escritorio(escritorio, cx);
        c.lugar = lugar;
        let esta = cx.weak_entity();
        let f = eu.clone();
        // a sessão nova de Bifurcar, um agente do sino, a aba da sala: abre onde ele já está ou, de preferência, no
        // mesmo lugar desta
        c.ao_abrir_agente = Some(Rc::new(move |agente, cx| {
            let _ = f.update(cx, |p: &mut Principal, cx| p.abrir_agente(agente, Some(lugar), cx));
        }));
        let f = eu.clone();
        c.ao_atender = Some(Rc::new(move |agente, cx| {
            let _ = f.update(cx, |p: &mut Principal, cx| p.atender(agente, Some(lugar), cx));
        }));
        let f = eu.clone();
        c.ao_mover = Some(Rc::new(move |agente, l, cx| {
            let _ = f.update(cx, |p: &mut Principal, cx| p.mover_agente(agente, l, cx));
        }));
        let f = eu.clone();
        c.ao_fechar = Some(Box::new(move |_, cx| {
            let (f, esta) = (f.clone(), esta.clone());
            cx.defer(move |cx| {
                let agente = esta.upgrade().and_then(|c| c.read(cx).agente_id.clone());
                let _ = f.update(cx, |p: &mut Principal, cx| p.fechar_lugar(lugar, agente, cx));
            });
        }));
        let f = eu.clone();
        c.ao_separar = Some(Rc::new(move |agente, _, cx| {
            let f = f.clone();
            cx.defer(move |cx| {
                let _ = f.update(cx, |p: &mut Principal, cx| p.separar_conversa(agente, cx));
            });
        }));
        let f = eu.clone();
        c.ao_outra_janela = Some(Rc::new(move |id, cx| {
            let _ = f.update(cx, |p: &mut Principal, cx| p.abrir_outra_janela(id, cx));
        }));
        // o menu do botão direito na aba da sessão: "Renomear sessão…" (o campo da barra lateral) e "Revelar no
        // escritório"
        let f = eu.clone();
        c.ao_renomear_sessao = Some(Rc::new(move |agente, x, y, window, cx| {
            let _ = f.update(cx, |p: &mut Principal, cx| p.abrir_renomear_conversa(&agente, x, y, window, cx));
        }));
        let f = eu.clone();
        c.ao_revelar = Some(Rc::new(move |agente, cx| {
            let _ = f.update(cx, |p: &mut Principal, cx| p.revelar_agente(&agente, cx));
        }));
        // "Ver" no histórico da pasta (o relógio da barra): a conversa só para ler, como no histórico de sessões
        let f = eu.clone();
        c.ao_ver_historico = Some(Rc::new(move |s, cx| {
            let _ = f.update(cx, |p: &mut Principal, cx| p.abrir_do_historico(s, cx));
        }));
        let f = eu.clone();
        c.ao_mudar_caixa = Some(Rc::new(move |cx| {
            let _ = f.update(cx, |p: &mut Principal, cx| p.guardar_caixas(cx));
        }));
        if lugar == Lugar::Embaixo {
            let f = eu.clone();
            c.ao_nova_no_painel = Some(Rc::new(move |cx| {
                let f = f.clone();
                cx.defer(move |cx| {
                    let _ = f.update(cx, |p: &mut Principal, cx| p.nova_sessao_no_painel(cx));
                });
            }));
            // o terminal comum do "+" e do Ctrl+J abre na pasta do projeto em foco na IDE
            let f = eu.clone();
            c.pasta_nova = Some(Rc::new(move |cx| f.upgrade().map(|p| p.read(cx).pasta_do_projeto(cx)).unwrap_or_else(|| (nucleo::caminhos::casa(), None))));
            let f = eu;
            c.ao_receber = Some(Rc::new(move |aba, antes, cx| {
                // só a sessão do Claude vem de outro lugar (o terminal comum mora no painel)
                if let Aba::Claude(agente) = aba {
                    let _ = f.update(cx, |p: &mut Principal, cx| p.receber_no_painel(agente, antes, cx));
                }
            }));
        }
        c
    })
}

impl Principal {
    /// Onde está a sessão do agente: numa aba do editor (da IDE aberta, ou guardada nela e voltando), no painel de
    /// baixo (entre as abas dele, aberto ou não) ou na janela solta (aberta).
    pub(super) fn onde_esta(&self, id: &str, cx: &gpui::App) -> Option<Lugar> {
        let ide = self.ide.as_ref().map(|(_, i)| i.read(cx));
        if ide.is_some_and(|i| i.conversa_de(id).is_some()) {
            return Some(Lugar::Editor);
        }
        if self.painel.read(cx).painel.contains(&Aba::Claude(id.to_string())) {
            return Some(Lugar::Embaixo);
        }
        if self.solta_aberta && self.solta.read(cx).agente_id.as_deref() == Some(id) {
            return Some(Lugar::Janela);
        }
        // a aba guardada na sala que acabou de abrir (as abas voltam no primeiro desenho)
        ide.filter(|i| i.guardada(id)).map(|_| Lugar::Editor)
    }

    /// A sessão do agente está à vista (a aba dele na frente no editor, no painel aberto ou na janela solta)?
    pub(super) fn a_vista(&self, id: &str, cx: &gpui::App) -> bool {
        match self.onde_esta(id, cx) {
            Some(Lugar::Editor) => self.ide.as_ref().is_some_and(|(_, i)| i.read(cx).conversa_a_vista(id)),
            Some(Lugar::Embaixo) => self.painel_aberto && self.painel.read(cx).aba_ativa() == Some(Aba::Claude(id.to_string())),
            Some(Lugar::Janela) => true,
            None => false,
        }
    }

    /// Abre a sessão do agente selecionado (a barra lateral, o feed, os avisos...).
    pub(super) fn abrir_conversa(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.selecionado.clone() {
            self.abrir_agente(id, None, cx);
        }
    }

    /// A sessão que acabou de abrir na sala, à vista e com a IDE da sala no centro. O agente ainda pode não estar no
    /// escritório (o Claude Code leva um instante para se anunciar): sem a sala dita aqui, a aba ia para a IDE de
    /// outro projeto, ou para o painel, e sumia ao voltar para o dela.
    pub(super) fn mostrar_sessao_nova(&mut self, id: String, sala: &str, preferido: Option<Lugar>, cx: &mut Context<Self>) {
        let snap = self.escritorio.read(cx).snapshot.clone();
        if let Some(r) = snap.rooms.iter().find(|r| r.id == sala || r.path == sala) {
            self.garantir_ide(r, &snap, cx);
        }
        self.abrir_agente(id, preferido, cx);
    }

    /// "Nova sessão no terminal" no painel de baixo vazio: o Claude Code num terminal, no próprio painel, na pasta do
    /// projeto aberto na IDE (sem IDE, na do agente selecionado).
    pub(super) fn nova_sessao_no_painel(&mut self, cx: &mut Context<Self>) {
        let Some(sala) = self.sala_da_vez(cx) else {
            self.avisar(tr!("Abra um projeto (ou escolha um agente) para começar uma sessão.").into(), cx);
            return;
        };
        self.abrir_sessao_na_sala(sala, false, Some((sessoes::ModoSessao::Terminal, Lugar::Embaixo)), cx);
    }

    /// Abre a sessão do agente: onde ela já está (vindo para a frente); senão, com o terminal separado ligado, na última
    /// janela de conversa usada; senão no lugar `preferido` (o da conversa de onde veio o pedido) ou, sem ele, no das
    /// Configurações. O agente fica selecionado na barra lateral.
    pub(crate) fn abrir_agente(&mut self, id: String, preferido: Option<Lugar>, cx: &mut Context<Self>) {
        self.selecionado = Some(id.clone());
        match self.onde_esta(&id, cx) {
            Some(Lugar::Editor) => {
                let ide = self.ide.as_ref().map(|(_, i)| i.clone());
                match ide {
                    Some(ide) if ide.read(cx).conversa_de(&id).is_some() => ide.update(cx, |i, cx| i.revelar_conversa(&id, cx)),
                    // guardada nas abas da sala que ainda vão voltar: entra no lugar dela, à frente
                    _ => self.colocar(id, Lugar::Editor, None, cx),
                }
            }
            Some(Lugar::Embaixo) => {
                self.painel_aberto = true;
                self.painel.update(cx, |c, cx| {
                    c.seguir(id, cx);
                    c.pedir_foco(cx);
                });
            }
            Some(Lugar::Janela) => self.solta.update(cx, |c, cx| c.pedir_foco(cx)),
            None => {
                if self.terminal_separado && self.mostrar_na_janela_da_vez(id.clone(), cx) {
                    return;
                }
                let l = preferido.unwrap_or_else(|| crate::preferencias::Preferencias::global(cx).lugar());
                self.colocar(id, l, None, cx);
            }
        }
        cx.notify();
    }

    /// Atende um chamado ("precisa de você": o sino, o "Responder" do aviso, a tecla do próximo pedido): vai à janela
    /// que já mostra a conversa; com o terminal separado ligado e ela fechada, vai à aba dela numa janela aberta ou abre
    /// uma; senão, abre como [`Self::abrir_agente`].
    pub(super) fn atender(&mut self, id: String, preferido: Option<Lugar>, cx: &mut Context<Self>) {
        let agentes = self.escritorio.read(cx).snapshot.agents.clone();
        if crate::janela_conversa::ir_para(&id, &agentes, cx) || self.abrir_na_janela_dela(&id, cx) {
            self.selecionado = Some(id);
            cx.notify();
            return;
        }
        self.abrir_agente(id, preferido, cx);
    }

    /// O sino de uma janela de conversa: a sessão que está aberta aqui dentro (no editor, no painel, na janela solta)
    /// aparece, com esta janela na frente; a que não está aqui aparece numa das janelas de conversa.
    pub(crate) fn atender_de_fora(&mut self, id: String, cx: &mut Context<Self>) {
        if self.onde_esta(&id, cx).is_none() {
            self.mostrar_numa_janela(id, cx);
            return;
        }
        self.abrir_agente(id, None, cx);
        let esc = self.escritorio.clone();
        crate::janela_principal::trazer(&esc, cx);
    }

    /// Com o terminal separado ligado, a conversa do agente (de um subagente, a de quem o chamou) aparece numa das
    /// janelas de conversa. `false`: ele está desligado, ou a sessão está aberta aqui dentro.
    pub(crate) fn abrir_na_janela_dela(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if !self.terminal_separado {
            return false;
        }
        let id = modelo::principal_da_conversa(id, &self.escritorio.read(cx).snapshot.agents).map_or_else(|| id.to_string(), |a| a.id.clone());
        if self.onde_esta(&id, cx).is_some() {
            return false;
        }
        self.mostrar_numa_janela(id, cx);
        true
    }

    /// A conversa que nenhuma janela mostra: a janela aberta que a tem numa aba troca para ela; sem uma, abre uma janela
    /// nova, sem mexer nas outras (a separada, se ela está fechada com o terminal separado ligado; senão, mais uma).
    fn mostrar_numa_janela(&mut self, id: String, cx: &mut Context<Self>) {
        let agentes = self.escritorio.read(cx).snapshot.agents.clone();
        if crate::janela_conversa::ir_para_a_aba(&id, &agentes, cx) {
            return;
        }
        let falta_a_separada = self.terminal_separado && !crate::janela_conversa::tem_a_separada(cx);
        if !falta_a_separada || !self.abrir_a_separada(id.clone(), cx) {
            self.abrir_outra_janela(id, cx);
        }
    }

    /// Põe a sessão do agente no lugar: numa aba do editor (da IDE aberta; sem ela, a da sala do agente; `pos`: o
    /// grupo e a ordem onde foi solta), no painel de baixo ou na janela solta. Sem IDE nem sala, a aba do editor fica
    /// no painel.
    pub(super) fn colocar(&mut self, id: String, lugar: Lugar, pos: Option<(usize, usize)>, cx: &mut Context<Self>) {
        if lugar == Lugar::Editor && self.ide.is_none() {
            self.selecionado = Some(id.clone());
            self.abrir_ide_do_selecionado(cx);
        }
        match crate::lugar_conversa::efetivo(lugar, self.ide.is_some()) {
            Lugar::Editor => {
                let Some((_, ide)) = self.ide.clone() else { return };
                let c = criar_conversa(Lugar::Editor, self.escritorio.clone(), self.eu.clone(), cx);
                c.update(cx, |c, cx| c.seguir(id.clone(), cx));
                ide.update(cx, |i, cx| i.abrir_conversa(&id, c, pos, cx));
            }
            Lugar::Embaixo => {
                self.painel_aberto = true;
                self.painel.update(cx, |c, cx| {
                    c.seguir(id, cx);
                    c.pedir_foco(cx);
                });
            }
            Lugar::Janela => {
                self.solta_aberta = true;
                self.solta.update(cx, |c, cx| {
                    c.seguir(id, cx);
                    c.pedir_foco(cx);
                });
            }
        }
    }

    /// Tira a sessão do agente de onde estiver (a aba do editor, o painel, a janela solta). O painel que fica sem
    /// aba nenhuma fecha.
    pub(super) fn tirar(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some((_, ide)) = self.ide.clone() {
            ide.update(cx, |i, cx| i.tirar_conversa(id, cx));
        }
        if self.painel.update(cx, |c, cx| c.tirar_agente(id, cx)) && !self.painel.read(cx).tem_terminal(cx) {
            self.painel_aberto = false;
        }
        if self.solta.read(cx).agente_id.as_deref() == Some(id) {
            self.solta_aberta = false;
            self.solta.update(cx, |c, _| c.largar_agente());
        }
    }

    /// "Mover para" na barra da conversa: a sessão sai de onde está e vai para o lugar escolhido (as próximas
    /// continuam abrindo onde as Configurações dizem).
    pub(super) fn mover_agente(&mut self, id: String, lugar: Lugar, cx: &mut Context<Self>) {
        if self.onde_esta(&id, cx) != Some(lugar) {
            self.tirar(&id, cx);
        }
        self.selecionado = Some(id.clone());
        match lugar {
            Lugar::Embaixo => self.receber_no_painel(id, None, cx),
            l if self.onde_esta(&id, cx) == Some(l) => self.abrir_agente(id, None, cx),
            l => self.colocar(id, l, None, cx),
        }
        cx.notify();
    }

    /// A sessão arrastada para o painel (ou "Mover para: Painel de baixo"): sai da aba do editor ou da janela solta e
    /// entra no painel antes da aba `antes` (`None`: no fim), à vista.
    pub(super) fn receber_no_painel(&mut self, id: String, antes: Option<Aba>, cx: &mut Context<Self>) {
        if let Some((_, ide)) = self.ide.clone() {
            ide.update(cx, |i, cx| i.tirar_conversa(&id, cx));
        }
        if self.solta.read(cx).agente_id.as_deref() == Some(id.as_str()) {
            self.solta_aberta = false;
            self.solta.update(cx, |c, _| c.largar_agente());
        }
        self.selecionado = Some(id.clone());
        self.painel_aberto = true;
        self.painel.update(cx, |c, cx| c.receber(id, antes, cx));
        cx.notify();
    }

    /// O que as abas das conversas na IDE pedem: fechou (a sessão continua), ir para o painel (arrastada para a faixa
    /// "Painel de baixo") ou vir para a área dos editores (arrastada do painel ou da janela solta).
    pub(super) fn pedido_da_aba(&mut self, pedido: crate::ide::PedidoConversa, cx: &mut Context<Self>) {
        use crate::ide::PedidoConversa as P;
        match pedido {
            P::Fechou(_) => {}
            P::ParaOPainel(id) => self.receber_no_painel(id, None, cx),
            P::Reabrir => self.reabrir_no_editor(cx),
            P::Receber(id, pos) => {
                // na IDE aberta, onde foi solta (mesmo um agente de outra sala)
                self.tirar(&id, cx);
                self.selecionado = Some(id.clone());
                self.colocar(id, Lugar::Editor, Some(pos), cx);
            }
        }
        cx.notify();
    }

    /// O "×" (ou Esc) da conversa num lugar: fecha o painel ou a janela solta (as sessões continuam); na aba do
    /// editor, a aba sai.
    fn fechar_lugar(&mut self, lugar: Lugar, agente: Option<String>, cx: &mut Context<Self>) {
        match lugar {
            Lugar::Embaixo => self.fechar_painel(cx),
            Lugar::Janela => self.fechar_solta(cx),
            Lugar::Editor => {
                // como o "×" da aba (fica para "Reabrir aba fechada")
                if let (Some(id), Some((_, ide))) = (agente, self.ide.clone()) {
                    ide.update(cx, |i, cx| i.fechar_aba_da_conversa(&id, cx));
                }
            }
        }
        cx.notify();
    }

    pub(super) fn fechar_painel(&mut self, cx: &mut Context<Self>) {
        self.painel_aberto = false;
        self.painel.update(cx, |c, _| c.parar());
    }

    pub(super) fn fechar_solta(&mut self, cx: &mut Context<Self>) {
        self.solta_aberta = false;
        self.solta.update(cx, |c, _| c.parar());
    }

    /// O botão do terminal na barra lateral e a tecla T: a sessão do agente à vista some (a aba do editor fecha, o
    /// painel ou a janela solta fecham); escondida ou fechada, aparece.
    pub(super) fn alternar_agente(&mut self, id: String, cx: &mut Context<Self>) {
        if !self.a_vista(&id, cx) {
            self.selecionado = Some(id.clone());
            self.abrir_ide_do_selecionado(cx);
            self.abrir_agente(id, None, cx);
            return;
        }
        match self.onde_esta(&id, cx) {
            Some(Lugar::Editor) => {
                if let Some((_, ide)) = self.ide.clone() {
                    ide.update(cx, |i, cx| i.tirar_conversa(&id, cx));
                }
            }
            Some(Lugar::Embaixo) => self.fechar_painel(cx),
            Some(Lugar::Janela) => self.fechar_solta(cx),
            None => {}
        }
        cx.notify();
    }

    /// Ctrl+` e Ctrl+J: abrem e fecham o painel de baixo (só ele; as abas do editor ficam). Reabre como estava; sem
    /// aba nenhuma, abre um terminal comum na pasta do projeto, como o do VS Code.
    pub(super) fn alternar_painel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.painel_aberto {
            self.fechar_painel(cx);
            window.focus(&self.foco, cx);
        } else {
            self.painel_aberto = true;
            // a pasta sai daqui (dentro do update do painel, a principal não pode ser lida)
            let pasta = self.pasta_do_projeto(cx);
            self.painel.update(cx, |c, cx| {
                if c.tem_terminal(cx) {
                    c.retomar(cx);
                } else {
                    c.novo_shell(pasta.0, pasta.1, cx);
                }
            });
        }
        cx.notify();
    }

    /// A pasta (e a conta) do terminal comum novo: a do projeto em foco na IDE (o subprojeto, se for o caso); sem IDE,
    /// a do projeto do agente selecionado; sem nenhum, a pasta pessoal.
    pub(crate) fn pasta_do_projeto(&self, cx: &gpui::App) -> (String, Option<String>) {
        let snap = &self.escritorio.read(cx).snapshot;
        if let Some((sala_id, ide)) = &self.ide {
            let i = ide.read(cx);
            let pasta = match i.foco_atual() {
                Some((sub, _)) if !sub.is_empty() => i.raiz.join(sub.replace('/', std::path::MAIN_SEPARATOR_STR)),
                _ => i.raiz.clone(),
            };
            if pasta.is_dir() {
                let conta = snap.rooms.iter().find(|r| r.id == *sala_id).and_then(|r| r.account.clone());
                return (pasta.to_string_lossy().into_owned(), conta);
            }
        }
        if let Some(sala) = self.sala_da_vez(cx).and_then(|id| snap.rooms.iter().find(|r| r.id == id))
            && std::path::Path::new(&sala.path).is_dir()
        {
            return (sala.path.clone(), sala.account.clone());
        }
        (nucleo::caminhos::casa(), None)
    }

    /// A conversa para a aba guardada de um agente que volta com as abas da sala (`None`: o agente não existe mais ou
    /// está em outro lugar). A IDE pede no desenho dela: aqui não se mexe nela.
    fn conversa_para_o_editor(&mut self, id: String, cx: &mut Context<Self>) -> Option<Entity<Conversa>> {
        if !self.escritorio.read(cx).snapshot.agents.iter().any(|a| a.id == id) {
            return None;
        }
        let noutro = self.painel.read(cx).painel.contains(&Aba::Claude(id.clone()))
            || (self.solta_aberta && self.solta.read(cx).agente_id.as_deref() == Some(id.as_str()))
            || self.separada.as_ref().and_then(|(_, c)| c.upgrade()).is_some_and(|c| c.read(cx).agente_id.as_deref() == Some(id.as_str()));
        if noutro {
            return None;
        }
        let c = criar_conversa(Lugar::Editor, self.escritorio.clone(), self.eu.clone(), cx);
        c.update(cx, |c, cx| c.seguir(id, cx));
        Some(c)
    }

    /// Liga a IDE nova às conversas: as abas guardadas voltam com a conversa criada aqui, e o que as abas pedem vem
    /// para cá.
    pub(super) fn ligar_ide_as_conversas(&self, ide: &mut crate::ide::Ide) {
        let f = self.eu.clone();
        ide.nova_conversa = Some(Rc::new(move |id, cx| f.update(cx, |p: &mut Principal, cx| p.conversa_para_o_editor(id, cx)).ok().flatten()));
        let f = self.eu.clone();
        ide.ao_conversa = Some(Rc::new(move |pedido, cx| {
            let _ = f.update(cx, |p: &mut Principal, cx| p.pedido_da_aba(pedido, cx));
        }));
        ide.painel_aberto = self.painel_aberto;
    }

    /// A conversa que mostra o agente agora (a aba dele no editor, o painel, a janela solta, a separada).
    pub(super) fn conversa_do_agente(&self, id: &str, cx: &gpui::App) -> Option<Entity<Conversa>> {
        let segue = |c: &Entity<Conversa>| c.read(cx).agente_id.as_deref() == Some(id);
        self.ide
            .as_ref()
            .and_then(|(_, i)| i.read(cx).conversa_de(id))
            .or_else(|| Some(self.painel.clone()).filter(|c| self.painel_aberto && segue(c)))
            .or_else(|| Some(self.solta.clone()).filter(|c| self.solta_aberta && segue(c)))
            .or_else(|| self.separada.as_ref().and_then(|(_, c)| c.upgrade()).filter(segue))
    }

    /// Escreve a menção vinda da IDE no terminal interativo de uma sessão da sala (as abas do editor a IDE já tentou):
    /// o painel, a janela solta ou a separada; senão a de um agente com sessão viva daqui (que abre). Roda dentro da
    /// IDE: ela não é tocada aqui (o agente que precisa abrir abre depois).
    pub(super) fn mencionar_na_sala(&mut self, sala_id: &str, texto: String, cx: &mut Context<Self>) -> bool {
        let abertas = [
            self.painel_aberto.then(|| self.painel.clone()),
            self.solta_aberta.then(|| self.solta.clone()),
            self.separada.as_ref().and_then(|(_, c)| c.upgrade()),
        ];
        for c in abertas.into_iter().flatten() {
            if c.read(cx).pasta_id().as_deref() == Some(sala_id) && c.update(cx, |c, cx| c.colar(texto.clone(), cx)) {
                return true;
            }
        }
        let snap = self.escritorio.read(cx).snapshot.clone();
        // a menção é relativa à pasta da IDE: vai para uma sessão que roda nela (levada para outro projeto ou não); a
        // menção (`@arquivo`) é do Claude Code: as sessões de outras IAs ficam de fora
        let vivo = snap.ptys.iter().filter(|p| !p.shell && p.outra_ia.is_none() && p.exited_at.is_none()).find(|p| snap.agents.iter().any(|a| a.id == p.agent_id && modelo::pasta_do_agente(a) == sala_id));
        let Some(p) = vivo else { return false };
        let id = p.agent_id.clone();
        let eu = self.eu.clone();
        cx.defer(move |cx| {
            let _ = eu.update(cx, |p: &mut Principal, cx| {
                p.abrir_agente(id.clone(), None, cx);
                if let Some(c) = p.conversa_do_agente(&id, cx) {
                    c.update(cx, |c, cx| {
                        c.colar(texto, cx);
                    });
                }
            });
        });
        true
    }

    /// Algum terminal de uma conversa daqui (o painel, a janela solta, as abas do editor) está com o foco?
    pub(super) fn terminal_em_foco(&self, window: &Window, cx: &gpui::App) -> bool {
        let no_editor = self.ide.as_ref().is_some_and(|(_, i)| i.read(cx).vistas_de_sessao().iter().any(|c| c.read(cx).terminal_em_foco(window, cx)));
        let na_saida = self.ide.as_ref().is_some_and(|(_, i)| i.read(cx).saida_em_foco(window, cx));
        no_editor || na_saida || self.painel.read(cx).terminal_em_foco(window, cx) || self.solta.read(cx).terminal_em_foco(window, cx)
    }

    /// As abas do painel e a caixa da janela solta mudaram: ficam guardadas.
    fn guardar_caixas(&mut self, cx: &mut Context<Self>) {
        self.caixa_salva = self.solta.read(cx).solta;
        self.painel_salvo = self.painel.read(cx).painel.clone();
        self.gravar_interface();
    }

    /// "Revelar no escritório" (o menu da aba da sessão): o agente fica selecionado na barra lateral (aberta, com a sala
    /// e o projeto dele abertos) e o painel dele aparece à direita. A IDE não muda de sala.
    pub(super) fn revelar_agente(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(a) = self.escritorio.read(cx).snapshot.agents.iter().find(|a| a.id == id).cloned() else { return };
        self.recolhidas.remove(&a.room_id);
        // num subprojeto ou num projeto vazio: as salas-mães e o projeto vazio também abrem
        let snap = self.escritorio.read(cx).snapshot.clone();
        self.abrir_caminho_da_sala(&snap, &a.room_id);
        self.secoes_fechadas.remove(&format!("{}
{}", a.room_id, a.project.as_deref().unwrap_or("")));
        self.lateral_aberta = true;
        self.selecionado = Some(a.id.clone());
        self.gaveta = Some(a.id.clone());
        self.gaveta_sala = None;
        self.estado_gaveta = Default::default();
        let id2 = a.id.clone();
        self.escritorio.update(cx, |e, _| {
            e.detalhe_de = Some(id2);
            e.historia.clear();
        });
        self.gravar_interface();
        cx.notify();
    }

    /// Botão da barra: leva a sessão para a janela separada (e as próximas também abrem lá).
    pub(super) fn separar_conversa(&mut self, agente: Option<String>, cx: &mut Context<Self>) {
        let ja_ligado = std::mem::replace(&mut self.terminal_separado, true);
        self.gravar_interface();
        if let Some(id) = agente {
            self.tirar(&id, cx);
            // desligado até aqui, as janelas abertas são avulsas: a separada é mais uma, sem mexer nelas
            let abriu = if ja_ligado { self.mostrar_na_janela_da_vez(id.clone(), cx) } else { self.abrir_a_separada(id.clone(), cx) };
            if !abriu {
                // sem janela: continua aqui dentro
                self.terminal_separado = false;
                self.gravar_interface();
                self.abrir_agente(id, None, cx);
            }
        }
        cx.notify();
    }

    /// "Voltar para dentro do Escritório" (na janela separada): desliga e abre aqui o que ela mostrava.
    pub(crate) fn voltar_para_dentro(&mut self, agente: Option<String>, cx: &mut Context<Self>) {
        self.terminal_separado = false;
        self.separada = None;
        self.gravar_interface();
        if let Some(id) = agente {
            self.abrir_agente(id, None, cx);
        }
        cx.notify();
    }
}
