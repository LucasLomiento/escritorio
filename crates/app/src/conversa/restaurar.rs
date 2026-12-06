//! Os terminais comuns que voltam ao reabrir o app, como o "persistent sessions" do VS Code, e a cor e o ícone das abas
//! deles ("Change Color" e "Change Icon").
//!
//! Fechar o app deixa os shells rodando nos guardiões (`sessoes/guardiao.rs`): ao reabrir, os guardados com as abas (no
//! `interface.json` e no `ide-abas.json`) voltam os mesmos, com a tela. O que não existe mais (o computador reiniciou,
//! o guardião ou o shell caiu com o app fechado) volta como um terminal novo, igual: na pasta em que abriu, com a conta,
//! o nome, o shell, a cor e o ícone, no mesmo lugar (a aba do painel, a posição no grupo dividido, a aba do editor).
//! Em cima dele, a linha "Sessão restaurada" (só na tela do app: nada vai para o shell) até o primeiro uso; e, acima do
//! prompt, as últimas linhas do terminal de antes, apagadas, se o app as guardou ao fechar. Com "Restaurar terminais ao
//! abrir o app" desligado, essas abas saem.

use super::*;
use crate::menu::{ItemMenu, Simbolo};
use crate::painel::{CorTerminal, IconeTerminal, Marca};

/// Até quando esperar a lista dos guardiões achados ao abrir o app, se ela não avisar que veio.
const ESPERA_DA_LISTA: std::time::Duration = std::time::Duration::from_secs(20);
/// Quantas linhas de cada terminal ficam guardadas ao fechar o app.
pub const LINHAS_GUARDADAS: usize = 200;
const ARQUIVO_DAS_TELAS: &str = "telas-terminais.json";

/// O arquivo com as últimas linhas de cada terminal, gravado ao fechar o app (na pasta de dados dele).
fn arquivo_das_telas() -> std::path::PathBuf {
    nucleo::Config::padrao().dados.join(ARQUIVO_DAS_TELAS)
}

/// Grava as últimas linhas dos terminais (o id do pty e o texto), no lugar das de antes: só os de agora ficam.
pub fn guardar_telas(telas: &HashMap<String, Vec<String>>) {
    let arq = arquivo_das_telas();
    if telas.is_empty() {
        let _ = std::fs::remove_file(&arq);
        return;
    }
    if let Some(d) = arq.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = arq.with_extension("json.tmp");
    if std::fs::write(&tmp, serde_json::to_vec(telas).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&tmp, &arq);
    }
}

/// As últimas linhas guardadas do terminal `id` (o que não voltou).
pub fn linhas_antigas(id: &str) -> Vec<String> {
    let telas: HashMap<String, Vec<String>> = std::fs::read(arquivo_das_telas()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    telas.get(id).cloned().unwrap_or_default()
}

/// O que vai na vista do terminal novo antes da tela do shell: as linhas do de antes, apagadas (sem as sequências de
/// controle que elas tivessem), e uma linha que separa. Sem linhas, nada.
pub fn antes_da_tela(linhas: &[String]) -> Option<String> {
    if linhas.is_empty() {
        return None;
    }
    let mut s = String::from("\x1b[0m\x1b[90m");
    for l in linhas {
        let limpa: String = l.chars().filter(|c| !c.is_control()).collect();
        s.push_str(&limpa);
        s.push_str("\r\n");
    }
    s.push_str(&format!("\x1b[2m── {} ──\x1b[0m\r\n", tr!("Sessão restaurada: acima, o fim do terminal anterior")));
    Some(s)
}

impl Conversa {
    /// A lista dos terminais já tem os guardiões achados ao abrir o app (ou o app abriu há mais de 20 s)?
    pub(super) fn lista_pronta(&self, cx: &App) -> bool {
        self.escritorio.as_ref().is_some_and(|e| e.read(cx).terminais_prontos) || self.nasceu.elapsed() > ESPERA_DA_LISTA
    }

    /// Esquece o nome, a cor e o ícone do terminal (ele fechou ou saiu das abas).
    pub(super) fn esquecer_shell(&mut self, id: &str) {
        self.nomes_shell.remove(id);
        self.marcas_shell.remove(id);
        self.guardados.remove(id);
        self.restaurando.remove(id);
    }

    /// A aba guardada do terminal aparece no painel antes de ele voltar (o mesmo, ou novo no lugar dele)?
    pub(super) fn guardado_aparece(&self, id: &str, cx: &App) -> bool {
        self.restaurando.contains(id) || (self.guardados.contains_key(id) && crate::preferencias::Preferencias::global(cx).restaurar_terminais)
    }

    /// Um terminal novo no lugar do guardado `velho`, cujo shell não existe mais: na pasta em que ele abriu (sumida, ou
    /// não guardada, como nas versões anteriores: a do projeto), com a conta, o nome, o shell, a cor e o ícone.
    pub(super) fn restaurar_guardado(&mut self, velho: &str, cx: &mut Context<Self>) {
        if !self.restaurando.insert(velho.to_string()) {
            return;
        }
        let g = self.guardados.get(velho).cloned().unwrap_or_default();
        let nome = self.nomes_shell.get(velho).cloned().or(g.nome.clone());
        let marca = self.marcas_shell.get(velho).copied().unwrap_or(g.marca());
        let (cwd, conta) = if !g.cwd.is_empty() && std::path::Path::new(&g.cwd).is_dir() {
            (g.cwd.clone(), g.conta.clone())
        } else {
            match self.pasta_nova.clone() {
                Some(f) => f(cx),
                None => (nucleo::caminhos::casa(), g.conta.clone()),
            }
        };
        if self.so_terminal {
            self.cwd = Some(cwd.clone());
        }
        let extra = Extra { nome, marca, no_lugar_de: Some(velho.to_string()), ..Default::default() };
        self.novo_shell_em(cwd, conta, g.shell, extra, cx);
    }

    /// O terminal novo `novo` abriu no lugar do guardado `velho`: a mesma aba (no painel, a posição e o grupo dividido;
    /// no editor, a aba é a desta conversa e passa ao id novo sozinha). O teclado não vem para ele (o app acabou de abrir).
    pub(super) fn no_lugar_do_guardado(&mut self, velho: &str, novo: &str, cx: &mut Context<Self>) {
        self.restaurando.remove(velho);
        self.nomes_shell.remove(velho);
        self.marcas_shell.remove(velho);
        self.guardados.remove(velho);
        if self.so_terminal {
            if self.shell_esperado.as_deref() == Some(velho) {
                self.shell_esperado = None;
            }
            self.shell_atual = Some(novo.to_string());
        } else {
            crate::painel::trocar_terminal(&mut self.painel, &mut self.divisoes, velho, novo);
            if self.shell_atual.as_deref() == Some(velho) || (self.shell_atual.is_none() && self.agente_id.is_none() && self.aba_ativa().is_none()) {
                self.mostrar_aba_de_shell(novo, cx);
            }
            self.avisar_mudanca(cx);
        }
        // a linha "Sessão restaurada" sai no primeiro uso (uma tecla no terminal)
        if let Some(v) = self.shells.iter().find(|s| s.id == novo).map(|s| s.vista.clone()) {
            self.sumir_a_linha_no_uso(novo, &v, cx);
        }
        cx.notify();
    }

    /// Não deu para abrir o terminal novo no lugar do guardado: a aba sai (no editor, no próximo desenho).
    pub(super) fn desistir_de_restaurar(&mut self, extra: &Extra, cx: &mut Context<Self>) {
        let Some(velho) = extra.no_lugar_de.clone() else { return };
        if self.so_terminal {
            self.restaurando.remove(&velho);
            self.shell_esperado = None;
            self.fechar_aba_pendente = true;
        } else {
            self.tirar_do_grupo(&velho);
            self.painel.retain(|a| *a != crate::painel::Aba::Shell(velho.clone()));
            self.esquecer_shell(&velho);
            self.avisar_mudanca(cx);
        }
        cx.notify();
    }

    /// A primeira tecla no terminal restaurado tira a linha "Sessão restaurada" de cima dele.
    pub(super) fn sumir_a_linha_no_uso(&mut self, id: &str, vista: &Entity<TerminalView>, cx: &mut Context<Self>) {
        let id = id.to_string();
        cx.subscribe(vista, move |this: &mut Conversa, _, ev: &terminal::EventoTerminal, cx| {
            if let terminal::EventoTerminal::Entrada(_) = ev {
                this.dispensar_restaurado(&id, cx);
            }
        })
        .detach();
    }

    /// Tira a linha "Sessão restaurada" do terminal (o "×" dela, ou o primeiro uso).
    pub(super) fn dispensar_restaurado(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(s) = self.shells.iter_mut().find(|s| s.id == id && s.restaurado) {
            s.restaurado = false;
            cx.notify();
        }
    }

    /// O terminal está com a linha "Sessão restaurada"?
    pub fn restaurado(&self, id: &str) -> bool {
        self.shells.iter().any(|s| s.id == id && s.restaurado)
    }

    /// A linha "Sessão restaurada", em cima do terminal novo que tomou o lugar de um que não existia mais.
    pub(super) fn linha_restaurada(&self, id: &str, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.restaurado(id) {
            return None;
        }
        let id2 = id.to_string();
        Some(
            div()
                .id(SharedString::from(format!("restaurado:{id}")))
                .debug_selector({
                    let id = id.to_string();
                    move || format!("terminal-restaurado:{id}")
                })
                .flex_none()
                .h(px(22.))
                .mb(px(4.))
                .px(px(6.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(4.))
                .bg(Hsla { a: 0.06, ..t.texto })
                .text_size(px(12.))
                .text_color(t.apagado)
                .child(svg().path("icons/rotate-ccw.svg").size(px(12.)).text_color(t.apagado))
                .child(div().flex_1().min_w_0().truncate().child(tr!("Sessão restaurada: o terminal anterior não existe mais; este é novo, na mesma pasta.")))
                .child(
                    div()
                        .id(SharedString::from(format!("restaurado-fechar:{id}")))
                        .debug_selector({
                            let id = id.to_string();
                            move || format!("restaurado-fechar:{id}")
                        })
                        .flex_none()
                        .px(px(4.))
                        .rounded(px(3.))
                        .hover(|d| d.bg(t.el_hover).text_color(t.texto))
                        .tooltip(crate::dica::dica(tr!("Esconder")))
                        .child("×")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.dispensar_restaurado(&id2, cx);
                        })),
                )
                .into_any_element(),
        )
    }

    // ------------------------------------------------------------ a cor e o ícone da aba

    /// A cor e o ícone dados ao terminal.
    pub fn marca_do_shell(&self, id: &str) -> Marca {
        self.marcas_shell.get(id).copied().unwrap_or_default()
    }

    /// Muda a cor (ou o ícone) do terminal; os dois vazios, a aba volta ao de sempre.
    pub fn mudar_marca(&mut self, id: &str, f: impl FnOnce(&mut Marca), cx: &mut Context<Self>) {
        let mut m = self.marca_do_shell(id);
        f(&mut m);
        if m.vazia() {
            self.marcas_shell.remove(id);
        } else {
            self.marcas_shell.insert(id.to_string(), m);
        }
        self.avisar_mudanca(cx);
        cx.notify();
    }

    /// Os itens dos menus "Mudar cor…" (com `Sem cor`) e "Mudar ícone…" (com `Ícone padrão`), a atual marcada. `abrir`
    /// mostra o menu no lugar do anterior (o do painel ou o da IDE).
    pub fn itens_de_cor(este: WeakEntity<Conversa>, id: &str, atual: Marca, t: &Tema) -> Vec<ItemMenu> {
        let cores = crate::terminal_ui::cores(t);
        let item = |rotulo: String, simbolo: Simbolo, marcado: bool, cor: Option<CorTerminal>| {
            let (este, id) = (este.clone(), id.to_string());
            let it = ItemMenu::novo(rotulo, move |_, cx| {
                let _ = este.update(cx, |c: &mut Conversa, cx| c.mudar_marca(&id, |m| m.cor = cor, cx));
            })
            .simbolo(simbolo);
            if marcado { it.atalho("✓") } else { it }
        };
        let mut v: Vec<ItemMenu> = CorTerminal::TODAS
            .into_iter()
            .map(|c| item(traducao::traduzir(c.nome()).to_string(), Simbolo::Cor(cores.ansi[c.indice_ansi()]), atual.cor == Some(c), Some(c)))
            .collect();
        v.push(ItemMenu::Sep);
        v.push(item(tr!("Sem cor").into(), Simbolo::Vazio, atual.cor.is_none(), None));
        v
    }

    pub fn itens_de_icone(este: WeakEntity<Conversa>, id: &str, atual: Marca, t: &Tema) -> Vec<ItemMenu> {
        let cor = cor_da_marca(atual, t).unwrap_or(t.fraco);
        let item = |rotulo: String, simbolo: Simbolo, marcado: bool, icone: Option<IconeTerminal>| {
            let (este, id) = (este.clone(), id.to_string());
            let it = ItemMenu::novo(rotulo, move |_, cx| {
                let _ = este.update(cx, |c: &mut Conversa, cx| c.mudar_marca(&id, |m| m.icone = icone, cx));
            })
            .simbolo(simbolo);
            if marcado { it.atalho("✓") } else { it }
        };
        let mut v: Vec<ItemMenu> = IconeTerminal::TODOS.into_iter().map(|i| item(traducao::traduzir(i.nome()).to_string(), Simbolo::Icone(i.svg(), cor), atual.icone == Some(i), Some(i))).collect();
        v.push(ItemMenu::Sep);
        v.push(item(tr!("Ícone padrão").into(), Simbolo::Vazio, atual.icone.is_none(), None));
        v
    }

    /// "Mudar cor…" e "Mudar ícone…" para o menu da aba: cada um troca o menu aberto pelo das cores / dos ícones
    /// (`abrir` mostra os itens no mesmo ponto).
    pub fn itens_de_marca(este: WeakEntity<Conversa>, id: &str, abrir: AbrirMenu) -> (ItemMenu, ItemMenu) {
        let (e1, id1, a1) = (este.clone(), id.to_string(), abrir.clone());
        let cor = ItemMenu::novo(tr!("Mudar cor…"), move |w, cx| {
            let Some(c) = e1.upgrade() else { return };
            let itens = Conversa::itens_de_cor(e1.clone(), &id1, c.read(cx).marca_do_shell(&id1), Tema::global(cx));
            a1(itens, w, cx);
        });
        let (e2, id2) = (este, id.to_string());
        let icone = ItemMenu::novo(tr!("Mudar ícone…"), move |w, cx| {
            let Some(c) = e2.upgrade() else { return };
            let itens = Conversa::itens_de_icone(e2.clone(), &id2, c.read(cx).marca_do_shell(&id2), Tema::global(cx));
            abrir(itens, w, cx);
        });
        (cor, icone)
    }

    /// O ícone da aba do terminal: o escolhido (ou, só com a cor, o do terminal) na cor dada; sem nenhum dos dois,
    /// `None` (quem desenha põe o de sempre).
    pub fn icone_da_marca(&self, id: &str, lado: f32, t: &Tema) -> Option<AnyElement> {
        let m = self.marca_do_shell(id);
        if m.vazia() {
            return None;
        }
        let caminho = m.icone.unwrap_or(IconeTerminal::Terminal).svg();
        let cor = cor_da_marca(m, t).unwrap_or(t.fraco);
        Some(svg().path(caminho).flex_none().size(px(lado)).text_color(cor).into_any_element())
    }

    /// A cor da risca embaixo da aba (`None`: sem cor).
    pub fn cor_da_aba(&self, id: &str, t: &Tema) -> Option<Hsla> {
        cor_da_marca(self.marca_do_shell(id), t)
    }

    /// O menu de botão direito da aba do painel, com o "Mudar cor…" e o "Mudar ícone…" abrindo o deles no mesmo ponto.
    pub(super) fn abrir_menu_no_lugar(&self, x: f32, y: f32, cx: &mut Context<Self>) -> AbrirMenu {
        let este = cx.entity().downgrade();
        Rc::new(move |itens, w, cx| {
            let _ = este.update(cx, |c: &mut Conversa, cx| c.abrir_menu_aba(x, y, itens, w, cx));
        })
    }
}

/// A cor da marca, das cores ANSI do tema do terminal.
pub fn cor_da_marca(m: Marca, t: &Tema) -> Option<Hsla> {
    m.cor.map(|c| crate::terminal_ui::cores(t).ansi[c.indice_ansi()])
}

impl Conversa {
    /// O que guardar do terminal `id` (com as abas): o que se sabe dele aqui e, do que não se sabe (o guardado que
    /// ainda não voltou, sem a pasta), o que foi lido do disco, com o nome, a cor e o ícone de agora.
    pub fn guardado_de(&self, id: &str, cx: &App) -> crate::painel::TerminalGuardado {
        self.terminal_fechado(id, cx).unwrap_or_else(|| {
            let m = self.marca_do_shell(id);
            crate::painel::TerminalGuardado { nome: self.nomes_shell.get(id).cloned(), cor: m.cor, icone: m.icone, ..self.guardados.get(id).cloned().unwrap_or_default() }
        })
    }

    /// O que guardar de cada terminal das abas do painel (os divididos também), pelo id do pty.
    pub fn terminais_guardados(&self, cx: &App) -> HashMap<String, crate::painel::TerminalGuardado> {
        crate::painel::todos_os_terminais(&self.painel, &self.divisoes).into_iter().map(|id| (id.clone(), self.guardado_de(&id, cx))).collect()
    }

    /// As últimas linhas de cada terminal aberto aqui (para guardar ao fechar o app).
    pub fn telas_dos_terminais(&self, cx: &App) -> Vec<(String, Vec<String>)> {
        self.shells.iter().map(|s| (s.id.clone(), s.vista.read(cx).ultimas_linhas(LINHAS_GUARDADAS))).filter(|(_, l)| !l.is_empty()).collect()
    }
}

#[cfg(test)]
mod testes_restaurar {
    use super::*;

    #[test]
    fn linhas_de_antes_entram_apagadas_e_sem_controle() {
        assert_eq!(antes_da_tela(&[]), None);
        let s = antes_da_tela(&["$ cargo build".into(), "erro\x1b[31m!\x07".into(), String::new()]).unwrap();
        // cinza, cada linha na dela; os caracteres de controle de dentro das linhas saem (só o texto volta)
        assert!(s.starts_with("\x1b[0m\x1b[90m$ cargo build\r\n"), "{s:?}");
        assert!(s.contains("erro[31m!\r\n\r\n"), "{s:?}");
        assert!(!s.contains('\x07'));
        assert!(s.ends_with("\x1b[0m\r\n") && s.contains("Sessão restaurada"), "{s:?}");
        // na tela do terminal, o texto como era, e a linha que separa por último
        let mut m = terminal::motor::Motor::novo(80, 10);
        m.alimentar(s.as_bytes(), &terminal::Cores::default());
        let linhas = m.ultimas_linhas(10);
        assert_eq!(linhas[0], "$ cargo build");
        assert!(linhas.last().unwrap().contains("Sessão restaurada"), "{linhas:?}");
    }
}
