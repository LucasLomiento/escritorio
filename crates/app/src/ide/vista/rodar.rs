//! O ▶ da IDE: roda o arquivo aberto (Python, Node, shell…) e mostra a saída embaixo dos editores, abre uma página HTML
//! no navegador pelo servidor ao vivo e, no `package.json`, escolhe um dos scripts. Pelo botão na barra das abas, pelo
//! Ctrl+F5 e pelo botão direito. Nada roda sem esse clique.

use super::*;
use crate::ide::execucoes::{self, Estado, Execucoes, ALTURA_MIN, ALTURA_PADRAO};
use crate::ide::rodar::{self, Tipo};
use gpui::{Focusable as _, SharedString};
use std::path::Path;

/// A borda de cima do painel da saída sendo puxada.
#[derive(Clone, Debug)]
pub(super) struct ArrastoSaida;

fn ico(nome: &str) -> gpui::Svg {
    svg().path(SharedString::from(format!("icons/{nome}.svg")))
}

/// Sem o prefixo `\\?\` de um caminho canônico do Windows, que nem todo programa entende.
fn limpo(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\UNC\") {
        Some(resto) => PathBuf::from(format!(r"\\{resto}")),
        None => PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s)),
    }
}

/// A altura do painel numa área de `area` px: o mínimo dele e um pedaço dos editores sempre à vista.
fn limitar_altura(altura: f32, area: f32) -> f32 {
    let maximo = (area * 0.8).max(ALTURA_MIN);
    if altura.is_finite() { altura.clamp(ALTURA_MIN, maximo) } else { ALTURA_PADRAO.min(maximo) }
}

impl Ide {
    /// O arquivo, a pasta do projeto dele (a do projeto em foco, a da sala ou, num avulso, a do próprio arquivo) e a
    /// pasta até onde procurar o ambiente virtual e o `node_modules`.
    fn onde_roda(&self, caminho: &str) -> Option<(PathBuf, PathBuf, PathBuf)> {
        let arquivo = limpo(&resolver_aba(&self.raiz, caminho)?);
        let sala = limpo(&std::fs::canonicalize(&self.raiz).ok()?);
        if !arquivo.starts_with(&sala) {
            let pasta = arquivo.parent()?.to_path_buf();
            return Some((arquivo, pasta.clone(), pasta));
        }
        let foco = resolver_dentro(&self.raiz, &self.pasta_foco()).map(|p| limpo(&p)).filter(|p| arquivo.starts_with(p));
        Some((arquivo, foco.unwrap_or_else(|| sala.clone()), sala))
    }

    /// O que foi digitado no arquivo e ainda não foi salvo vai para o disco antes de rodar. `false`: não deu (o aviso já
    /// está na tela).
    fn salvar_antes_de_rodar(&mut self, caminho: &str, cx: &mut Context<Self>) -> bool {
        let suja = |ide: &Ide| ide.abas.iter().position(|a| a.diff.is_none() && a.caminho == caminho && a.sujo);
        if let Some(i) = suja(self) {
            self.salvar_aba(i, false, cx);
        }
        let ficou = suja(self).is_some();
        if ficou && self.nota_ativa().is_none() {
            self.aviso(tr!("O arquivo mudou no disco: salve antes de rodar.").into());
        }
        !ficou
    }

    /// Roda (ou abre no navegador) o arquivo da aba ativa; no `package.json`, mostra os scripts.
    pub(super) fn rodar_ativa(&mut self, cx: &mut Context<Self>) {
        let Some(a) = self.ativa().and_then(|i| self.abas.get(i)).filter(|a| a.diff.is_none() && matches!(a.vista, Vista::Editor(_))) else { return };
        let (caminho, g) = (a.caminho.clone(), a.grupo);
        // pelo teclado, o menu dos scripts abre no canto de cima do grupo, perto do botão
        let b = self.rolagem_abas[g].bounds();
        self.rodar_arquivo(&caminho, f32::from(b.right()), f32::from(b.bottom()), cx);
    }

    /// O ▶ de um arquivo (`x` e `y`: onde abrir o menu dos scripts do `package.json`).
    pub(super) fn rodar_arquivo(&mut self, caminho: &str, x: f32, y: f32, cx: &mut Context<Self>) {
        match rodar::tipo(caminho, cfg!(windows)) {
            Some(Tipo::Html) => self.abrir_ao_vivo(caminho, cx),
            Some(Tipo::Script(l)) => {
                if !self.salvar_antes_de_rodar(caminho, cx) {
                    cx.notify();
                    return;
                }
                let Some((arquivo, pasta, raiz)) = self.onde_roda(caminho) else { return self.sumiu(cx) };
                let comando = com_este_computador(|s| rodar::comando(l, &arquivo, &raiz, s));
                self.pedir_execucao(caminho.to_string(), nome_de(caminho), comando, pasta, l.programa(), cx);
            }
            Some(Tipo::Pacote) => self.menu_dos_scripts(caminho, x, y, cx),
            None => {}
        }
        cx.notify();
    }

    fn pedir_execucao(&mut self, chave: String, nome: String, comando: Option<rodar::Comando>, pasta: PathBuf, falta: &str, cx: &mut Context<Self>) {
        let Some(c) = comando else {
            self.aviso(trf!("Não achei o {programa} neste computador. Instale e tente de novo.", programa = falta));
            return;
        };
        let pedido = sessoes::execucao::Pedido { programa: c.programa, args: c.args, pasta, cols: 80, rows: 12 };
        let sala = self.raiz.clone();
        // fora deste update: o terminal novo redesenha a IDE
        cx.defer(move |cx| execucoes::rodar(&sala, chave, nome, pedido, cx));
    }

    fn sumiu(&mut self, cx: &mut Context<Self>) {
        self.aviso(tr!("Não foi possível abrir o arquivo.").into());
        cx.notify();
    }

    /// Os scripts do `package.json`, cada um com o comando dele na dica.
    fn menu_dos_scripts(&mut self, caminho: &str, x: f32, y: f32, cx: &mut Context<Self>) {
        if !self.salvar_antes_de_rodar(caminho, cx) {
            return;
        }
        let Some((arquivo, _, raiz)) = self.onde_roda(caminho) else { return self.sumiu(cx) };
        let scripts = std::fs::read_to_string(&arquivo).map(|t| rodar::scripts_do_pacote(&t)).unwrap_or_default();
        if scripts.is_empty() {
            self.nota(tr!("Este package.json não tem scripts.").into());
            return;
        }
        let pasta = arquivo.parent().map(Path::to_path_buf).unwrap_or_else(|| raiz.clone());
        let fraca = cx.entity().downgrade();
        let itens = scripts
            .into_iter()
            .map(|(nome, faz)| {
                let (f, arquivo, raiz, pasta) = (fraca.clone(), arquivo.clone(), raiz.clone(), pasta.clone());
                let (chave, n) = (format!("{caminho}#{nome}"), nome.clone());
                ItemMenu::novo(nome, move |_, cx| {
                    let _ = f.update(cx, |ide: &mut Ide, cx| {
                        let comando = com_este_computador(|s| rodar::comando_do_pacote(&arquivo, &raiz, &n, s));
                        ide.pedir_execucao(chave.clone(), n.clone(), comando, pasta.clone(), "Node.js", cx);
                        cx.notify();
                    });
                })
                .dica(Some(faz))
            })
            .collect();
        self.menu = Some(Menu::novo(x, y, itens));
        cx.notify();
    }

    /// Abre a página no navegador, pelo servidor ao vivo do projeto.
    fn abrir_ao_vivo(&mut self, caminho: &str, cx: &mut Context<Self>) {
        if !self.salvar_antes_de_rodar(caminho, cx) {
            return;
        }
        let Some((arquivo, pasta, _)) = self.onde_roda(caminho) else { return self.sumiu(cx) };
        let rel = arquivo.strip_prefix(&pasta).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default();
        match execucoes::endereco_ao_vivo(&self.raiz, &pasta, &rel, cx) {
            Ok(url) => self.abrir_no_navegador(&url, cx),
            Err(erro) => self.aviso(trf!("Não deu para abrir o servidor: {erro}", erro = erro.to_string())),
        }
    }

    /// Os itens do botão direito num arquivo (na árvore, na aba e no editor).
    pub(super) fn itens_de_rodar(&self, caminho: &str, x: f32, y: f32, cx: &mut Context<Self>) -> Vec<ItemMenu> {
        let Some(tipo) = rodar::tipo(caminho, cfg!(windows)).filter(|_| resolver_aba(&self.raiz, caminho).is_some_and(|p| p.is_file())) else { return Vec::new() };
        let rotulo = match tipo {
            Tipo::Html => tr!("Abrir no navegador"),
            Tipo::Script(_) => tr!("Rodar"),
            Tipo::Pacote => tr!("Rodar um script…"),
        };
        let (fraca, caminho) = (cx.entity().downgrade(), caminho.to_string());
        vec![
            ItemMenu::novo(rotulo, move |_, cx| {
                let (f, c) = (fraca.clone(), caminho.clone());
                // depois de este menu fechar: o `package.json` abre outro no lugar
                cx.defer(move |cx| {
                    let _ = f.update(cx, |ide: &mut Ide, cx| ide.rodar_arquivo(&c, x, y, cx));
                });
            })
            .atalho(crate::atalhos::rotulo(cx, crate::atalhos::Acao::RodarArquivo)),
        ]
    }

    /// Na barra das abas do grupo: o ▶ (ou o do navegador) do arquivo ativo e, no último grupo, o servidor ao vivo que
    /// estiver no ar.
    pub(super) fn botoes_de_rodar(&self, g: usize, t: &Tema, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut botoes = Vec::new();
        if g + 1 == self.grupos {
            for s in cx.try_global::<Execucoes>().map(|e| e.servidores.as_slice()).unwrap_or_default().iter().filter(|s| s.sala == self.raiz) {
                let (pasta, url) = (s.pasta.clone(), s.servidor.endereco(""));
                let porta = s.servidor.porta();
                botoes.push(
                    div()
                        .id(SharedString::from(format!("ide-servidor:{porta}")))
                        .debug_selector(|| "ide-servidor".into())
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(5.))
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(6.))
                        .text_size(px(t.fontes.ui_tamanho * 0.8125))
                        .text_color(t.sucesso)
                        .hover(|d| d.bg(t.hover))
                        .tooltip(crate::dica::dica(trf!("Servidor ao vivo em {url}: a página recarrega ao salvar", url)))
                        .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                            let p = ev.position();
                            this.menu_do_servidor(pasta.clone(), url.clone(), f32::from(p.x), f32::from(p.y), cx);
                        }))
                        .child(ico("radio").size(px(13.)).text_color(t.sucesso))
                        .child(format!(":{porta}"))
                        .into_any_element(),
                );
            }
        }
        let ativa = self.ativa_do(g).and_then(|i| self.abas.get(i)).filter(|a| a.diff.is_none() && matches!(a.vista, Vista::Editor(_)));
        let Some((caminho, tipo)) = ativa.and_then(|a| Some((a.caminho.clone(), rodar::tipo(&a.caminho, cfg!(windows))?))) else { return botoes };
        let (icone, texto) = match tipo {
            Tipo::Html => ("globe", tr!("Abrir no navegador (recarrega ao salvar)")),
            Tipo::Script(_) => ("play", tr!("Rodar o arquivo")),
            Tipo::Pacote => ("play", tr!("Rodar um script do projeto")),
        };
        botoes.push(
            div()
                .id(SharedString::from(format!("ide-rodar:{g}")))
                .debug_selector(move || format!("ide-rodar:{g}"))
                .size(px(24.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .hover(|d| d.bg(t.hover))
                .tooltip(crate::dica::dica(crate::atalhos::com_tecla(cx, texto, crate::atalhos::Acao::RodarArquivo)))
                .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                    this.focar_grupo(g, cx);
                    let p = ev.position();
                    this.rodar_arquivo(&caminho, f32::from(p.x), f32::from(p.y) + 10., cx);
                }))
                .child(ico(icone).size(px(15.)).text_color(if tipo == Tipo::Html { t.apagado } else { t.sucesso }))
                .into_any_element(),
        );
        botoes
    }

    fn menu_do_servidor(&mut self, pasta: PathBuf, url: String, x: f32, y: f32, cx: &mut Context<Self>) {
        let (f1, f2, u1, u2) = (cx.entity().downgrade(), cx.entity().downgrade(), url.clone(), url);
        let itens = vec![
            ItemMenu::novo(tr!("Abrir no navegador"), move |_, cx| {
                let _ = f1.update(cx, |ide: &mut Ide, cx| ide.abrir_no_navegador(&u1, cx));
            }),
            ItemMenu::novo(tr!("Copiar endereço"), move |_, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(u2.clone()));
                let _ = f2.update(cx, |ide: &mut Ide, cx| {
                    ide.nota(trf!("Copiado: {r2}", r2 = u2));
                    cx.notify();
                });
            }),
            ItemMenu::Sep,
            ItemMenu::novo(tr!("Parar o servidor"), move |_, cx| execucoes::parar_servidor(&pasta, cx)),
        ];
        self.menu = Some(Menu::novo(x, y, itens));
        cx.notify();
    }

    // ------------------------------------------------------------ o painel da saída

    /// O teclado está no terminal de um script (as letras são dele, não dos atalhos da janela)?
    pub fn saida_em_foco(&self, window: &Window, cx: &App) -> bool {
        cx.try_global::<Execucoes>().is_some_and(|e| e.da_sala(&self.raiz).any(|i| i.vista.read(cx).focus_handle(cx).is_focused(window)))
    }

    /// Os editores com a saída embaixo (só eles, se nada rodou neste projeto).
    pub(super) fn com_a_saida(&self, editores: gpui::Div, t: &Tema, cx: &mut Context<Self>) -> AnyElement {
        let area = div().flex_1().min_w_0().h_full().flex().flex_col().child(editores);
        let Some(saida) = self.saida_el(t, cx) else { return area.into_any_element() };
        area.on_drag_move(cx.listener(|_, ev: &gpui::DragMoveEvent<ArrastoSaida>, _, cx| {
            let nova = limitar_altura(f32::from(ev.bounds.bottom() - ev.event.position.y), f32::from(ev.bounds.size.height));
            execucoes::mudar_altura(nova, cx);
        }))
        .child(saida)
        .into_any_element()
    }

    fn saida_el(&self, t: &Tema, cx: &mut Context<Self>) -> Option<AnyElement> {
        let e = cx.try_global::<Execucoes>()?;
        let ativa = e.ativa(&self.raiz)?;
        let (id, vista, rodando) = (ativa.id, ativa.vista.clone(), ativa.estado == Estado::Rodando);
        let (recolhida, altura) = (e.recolhida(&self.raiz), e.altura());
        let abas: Vec<(u64, String, Estado)> = e.da_sala(&self.raiz).map(|i| (i.id, i.nome.clone(), i.estado)).collect();
        let sala = self.raiz.clone();
        let botao = |nome: &'static str, icone: &'static str, dica: &'static str| {
            div()
                .id(nome)
                .debug_selector(move || nome.into())
                .size(px(24.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .hover(|d| d.bg(t.hover))
                .tooltip(crate::dica::dica(dica))
                .child(ico(icone).size(px(14.)).text_color(t.apagado))
        };
        let barra = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .h(px(32.))
            .px(px(6.))
            .bg(t.abas)
            .text_size(px(t.fontes.ui_tamanho * 0.8125))
            .child(div().id("saida-abas").flex().flex_1().min_w_0().items_center().gap(px(2.)).overflow_x_scroll().children(abas.into_iter().map(|(i, nome, estado)| {
                let on = i == id;
                let sala = sala.clone();
                let cor = match estado {
                    Estado::Rodando => t.sucesso,
                    Estado::Acabou(0) | Estado::Parado => t.apagado,
                    Estado::Acabou(_) | Estado::Falhou => t.erro,
                };
                let grupo = SharedString::from(format!("saida-g:{i}"));
                div()
                    .id(SharedString::from(format!("saida:{i}")))
                    .debug_selector({
                        let nome = nome.clone();
                        move || format!("saida:{nome}")
                    })
                    .group(grupo.clone())
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .pl(px(8.))
                    .pr(px(4.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .text_color(if on { t.texto } else { t.apagado })
                    .when(on, |d| d.bg(t.selecionado))
                    .hover(|d| d.text_color(t.texto))
                    .on_click(move |_, _, cx| execucoes::mostrar(&sala, i, cx))
                    .child(div().flex_none().size(px(7.)).rounded_full().bg(cor))
                    .child(nome)
                    .child(
                        div()
                            .id(SharedString::from(format!("saida-fechar:{i}")))
                            .debug_selector(move || format!("saida-fechar:{i}"))
                            .size(px(18.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.))
                            .when(!on, |d| d.invisible().group_hover(grupo, |s| s.visible()))
                            .hover(|d| d.bg(t.hover))
                            .tooltip(crate::dica::dica(if estado == Estado::Rodando { tr!("Encerrar e fechar") } else { tr!("Fechar") }))
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                execucoes::fechar(i, cx);
                            })
                            .child("×"),
                    )
            })))
            .child(botao("saida-de-novo", "rotate-cw", tr!("Rodar de novo")).on_click(move |_, _, cx| execucoes::rodar_de_novo(id, cx)))
            .when(rodando, |d| d.child(botao("saida-parar", "square", tr!("Encerrar")).on_click(move |_, _, cx| execucoes::parar(id, cx))))
            .child(
                botao("saida-recolher", if recolhida { "chevron-up" } else { "chevron-down" }, if recolhida { tr!("Mostrar a saída") } else { tr!("Recolher a saída") })
                    .on_click(cx.listener(|this, _, _, cx| execucoes::alternar_recolhida(&this.raiz, cx))),
            );
        let foco = t.foco;
        Some(
            div()
                .relative()
                .flex()
                .flex_col()
                .flex_none()
                .w_full()
                .border_t_1()
                .border_color(t.linha)
                // na área pequena (a janela encolheu), os editores não somem
                .when(!recolhida, |d| d.h(px(altura)).max_h(gpui::relative(0.8)))
                .child(barra)
                .when(!recolhida, |d| {
                    d.child(div().debug_selector(|| "saida-terminal".into()).flex_1().min_h_0().w_full().px(px(8.)).pt(px(4.)).child(vista)).child(
                        div()
                            .id("saida-alca")
                            .debug_selector(|| "saida-alca".into())
                            .absolute()
                            .top(px(-3.))
                            .left_0()
                            .right_0()
                            .h(px(6.))
                            .flex()
                            .items_center()
                            .cursor(gpui::CursorStyle::ResizeUpDown)
                            .occlude()
                            .group("saida-alca")
                            .child(div().w_full().h(px(2.)).group_hover("saida-alca", move |d| d.bg(foco.opacity(0.8))))
                            .on_click(|ev: &gpui::ClickEvent, _, cx| {
                                if ev.click_count() >= 2 {
                                    execucoes::mudar_altura(ALTURA_PADRAO, cx);
                                }
                            })
                            .on_drag(ArrastoSaida, |_, _, _, cx| cx.new(|_| crate::janela_movel::Nada)),
                    )
                })
                .into_any_element(),
        )
    }
}

/// Os programas deste computador, com o PATH de agora (um Python instalado com o app aberto já aparece). Nos testes, os
/// de mentira.
fn com_este_computador<R>(f: impl FnOnce(&crate::editor_externo::Sistema) -> R) -> R {
    let path = if cfg!(test) { "instalados".to_string() } else { sessoes::ambiente::path_atual().to_string_lossy().into_owned() };
    let var = move |n: &str| if n.eq_ignore_ascii_case("PATH") { Some(path.clone()) } else { std::env::var(n).ok() };
    let existe = |p: &Path| {
        if cfg!(test) {
            return p.starts_with("instalados") && p.file_stem().is_some_and(|n| ["python", "python3", "npm"].iter().any(|x| n == *x));
        }
        // o atalho da Microsoft Store não se deixa abrir como arquivo: só a entrada dele diz que existe
        p.is_file() || (rodar::da_loja(p) && std::fs::symlink_metadata(p).is_ok())
    };
    f(&crate::editor_externo::Sistema { windows: cfg!(windows), var: &var, existe: &existe })
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::ide::execucoes::testes::pedidos;
    use crate::ide::testes_arrasto::{abrir, arrastar, caixa, janela_com_ide, preparar, redesenhar};
    use gpui::{Modifiers, TestAppContext, VisualTestContext};
    use sessoes::Saida;

    fn clicar(vcx: &mut VisualTestContext, seletor: &str) {
        let p = caixa(vcx, seletor.into()).center();
        vcx.simulate_click(p, Modifiers::none());
        redesenhar(vcx);
    }

    fn tem(vcx: &mut VisualTestContext, seletor: &'static str) -> bool {
        vcx.debug_bounds(seletor).is_some()
    }

    fn projeto(arquivos: &[(&str, &str)]) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        for (a, texto) in arquivos {
            std::fs::create_dir_all(d.path().join(a).parent().unwrap()).unwrap();
            std::fs::write(d.path().join(a), texto).unwrap();
        }
        d
    }

    fn estado(vcx: &mut VisualTestContext) -> Option<Estado> {
        vcx.update(|_, cx| cx.try_global::<Execucoes>().and_then(|e| e.itens.last().map(|i| i.estado)))
    }

    fn tela(vcx: &mut VisualTestContext) -> String {
        vcx.update(|_, cx| {
            let v = cx.global::<Execucoes>().itens.last().unwrap().vista.clone();
            v.read(cx).ultimas_linhas(50).join("\n")
        })
    }

    #[gpui::test]
    fn o_botao_roda_o_script_e_mostra_a_saida(cx: &mut TestAppContext) {
        preparar(cx);
        let d = projeto(&[("oi.py", "print('oi')\n"), ("leia.md", "# oi")]);
        let (ide, vcx) = janela_com_ide(cx, d.path());
        // um arquivo que não se roda não tem o botão
        abrir(&ide, vcx, "leia.md");
        redesenhar(vcx);
        assert!(!tem(vcx, "ide-rodar:0"));
        abrir(&ide, vcx, "oi.py");
        redesenhar(vcx);
        assert!(!tem(vcx, "saida-terminal"));
        clicar(vcx, "ide-rodar:0");
        let feitos = pedidos();
        assert_eq!(feitos.len(), 1);
        let (p, tx) = &feitos[0];
        assert!(p.programa.starts_with("instalados"), "{:?}", p.programa);
        assert_eq!(std::fs::canonicalize(&p.args[0]).unwrap(), std::fs::canonicalize(d.path().join("oi.py")).unwrap());
        assert!(!p.args[0].starts_with(r"\\?\"));
        assert_eq!(std::fs::canonicalize(&p.pasta).unwrap(), std::fs::canonicalize(d.path()).unwrap());
        assert!(tem(vcx, "saida-terminal") && tem(vcx, "saida:oi.py") && tem(vcx, "saida-parar"));
        // a saída e o fim, com o código
        tx.unbounded_send(Saida::Dados("ola mundo\r\n".into())).unwrap();
        tx.unbounded_send(Saida::Fim(1)).unwrap();
        redesenhar(vcx);
        assert_eq!(estado(vcx), Some(Estado::Acabou(1)));
        let t = tela(vcx);
        assert!(t.contains("ola mundo") && t.contains("Terminou com o código 1"), "{t}");
        assert!(!tem(vcx, "saida-parar"));
        // recolher guarda só a barra; o "×" tira o painel
        clicar(vcx, "saida-recolher");
        assert!(!tem(vcx, "saida-terminal") && tem(vcx, "saida:oi.py"));
        clicar(vcx, "saida-recolher");
        assert!(tem(vcx, "saida-terminal"));
        let id = vcx.update(|_, cx| cx.global::<Execucoes>().itens[0].id);
        clicar(vcx, &format!("saida-fechar:{id}"));
        assert!(!tem(vcx, "saida:oi.py") && !tem(vcx, "saida-terminal"));
    }

    #[gpui::test]
    fn ctrl_f5_salva_e_roda_de_novo_so_depois_de_a_vez_anterior_acabar(cx: &mut TestAppContext) {
        preparar(cx);
        let d = projeto(&[("oi.py", "a = 1\n")]);
        let (ide, vcx) = janela_com_ide(cx, d.path());
        abrir(&ide, vcx, "oi.py");
        redesenhar(vcx);
        let ed = ide.read_with(vcx, |i, _| match &i.abas[0].vista {
            Vista::Editor(e) => e.clone(),
            _ => panic!("sem editor"),
        });
        ed.update_in(vcx, |e, window, cx| e.focus(window, cx));
        vcx.simulate_input("x");
        redesenhar(vcx);
        assert!(ide.read_with(vcx, |i, _| i.abas[0].sujo));
        vcx.simulate_keystrokes("ctrl-f5");
        redesenhar(vcx);
        // o que foi digitado foi para o disco antes
        assert_eq!(std::fs::read_to_string(d.path().join("oi.py")).unwrap(), "xa = 1\n");
        let primeira = pedidos();
        assert_eq!(primeira.len(), 1);
        // rodando ainda: espera a primeira acabar
        vcx.simulate_keystrokes("ctrl-f5");
        redesenhar(vcx);
        assert!(pedidos().is_empty());
        primeira[0].1.unbounded_send(Saida::Dados("velha\r\n".into())).unwrap();
        primeira[0].1.unbounded_send(Saida::Fim(0)).unwrap();
        redesenhar(vcx);
        let segunda = pedidos();
        assert_eq!(segunda.len(), 1);
        assert_eq!(estado(vcx), Some(Estado::Rodando));
        assert!(!tela(vcx).contains("velha"));
        // na mesma aba, e "Encerrar" diz que foi encerrado
        assert_eq!(vcx.update(|_, cx| cx.global::<Execucoes>().itens.len()), 1);
        clicar(vcx, "saida-parar");
        segunda[0].1.unbounded_send(Saida::Fim(0)).unwrap();
        redesenhar(vcx);
        assert_eq!(estado(vcx), Some(Estado::Parado));
        assert!(tela(vcx).contains("Encerrado depois de"));
    }

    #[gpui::test]
    fn sem_o_programa_instalado_avisa(cx: &mut TestAppContext) {
        preparar(cx);
        let d = projeto(&[("oi.rb", "puts 1\n")]);
        let (ide, vcx) = janela_com_ide(cx, d.path());
        abrir(&ide, vcx, "oi.rb");
        redesenhar(vcx);
        clicar(vcx, "ide-rodar:0");
        assert!(pedidos().is_empty() && !tem(vcx, "saida-terminal"));
        let nota = ide.read_with(vcx, |i, _| i.nota_ativa()).unwrap();
        assert!(nota.0.contains("Ruby") && nota.1, "{nota:?}");
    }

    #[gpui::test]
    fn o_package_json_escolhe_o_script(cx: &mut TestAppContext) {
        preparar(cx);
        let d = projeto(&[("web/package.json", r#"{"scripts":{"dev":"vite","build":"vite build"}}"#)]);
        let (ide, vcx) = janela_com_ide(cx, d.path());
        abrir(&ide, vcx, "web/package.json");
        redesenhar(vcx);
        clicar(vcx, "ide-rodar:0");
        assert!(pedidos().is_empty());
        clicar(vcx, "menu:dev");
        let feitos = pedidos();
        assert_eq!(feitos.len(), 1);
        assert_eq!(feitos[0].0.args, ["run", "dev"]);
        assert!(feitos[0].0.pasta.ends_with("web"));
        assert!(tem(vcx, "saida:dev"));
        // pelo botão direito: o segundo menu toma o lugar do primeiro
        ide.update(vcx, |i, cx| i.menu_arquivos(vec!["web/package.json".into()], 10., 10., true, cx));
        redesenhar(vcx);
        clicar(vcx, "menu:Rodar um script…");
        clicar(vcx, "menu:build");
        assert_eq!(pedidos()[0].0.args, ["run", "build"]);
    }

    #[gpui::test]
    fn a_pagina_abre_pelo_servidor_que_continua_no_ar(cx: &mut TestAppContext) {
        preparar(cx);
        let d = projeto(&[("site/minha página.html", "<body>oi</body>")]);
        let (ide, vcx) = janela_com_ide(cx, d.path());
        abrir(&ide, vcx, "site/minha página.html");
        redesenhar(vcx);
        let abertos = || crate::links_ui::ABERTOS_NO_TESTE.with(|a| std::mem::take(&mut *a.borrow_mut()));
        abertos();
        assert!(!tem(vcx, "ide-servidor"));
        clicar(vcx, "ide-rodar:0");
        clicar(vcx, "ide-rodar:0");
        let urls = abertos();
        assert_eq!(urls.len(), 2);
        assert_eq!(urls[0], urls[1]);
        assert!(urls[0].starts_with("http://127.0.0.1:") && urls[0].ends_with("/site/minha%20p%C3%A1gina.html"), "{urls:?}");
        // nada no painel da saída; o servidor aparece na barra e o menu dele o para
        assert!(!tem(vcx, "saida-terminal"));
        clicar(vcx, "ide-servidor");
        clicar(vcx, "menu:Parar o servidor");
        assert!(!tem(vcx, "ide-servidor"));
    }

    #[gpui::test]
    fn puxar_a_borda_muda_a_altura(cx: &mut TestAppContext) {
        preparar(cx);
        let d = projeto(&[("oi.py", "1\n")]);
        let (ide, vcx) = janela_com_ide(cx, d.path());
        abrir(&ide, vcx, "oi.py");
        redesenhar(vcx);
        clicar(vcx, "ide-rodar:0");
        let antes = caixa(vcx, "saida-terminal".into()).size.height;
        let de = caixa(vcx, "saida-alca".into()).center();
        arrastar(vcx, de, point(de.x, de.y - px(60.)));
        redesenhar(vcx);
        let depois = caixa(vcx, "saida-terminal".into()).size.height;
        assert!((f32::from(depois - antes) - 60.).abs() < 4., "{antes:?} {depois:?}");
    }

    #[test]
    fn a_altura_deixa_os_editores_a_vista() {
        assert_eq!(limitar_altura(300., 1000.), 300.);
        assert_eq!(limitar_altura(10., 1000.), ALTURA_MIN);
        assert_eq!(limitar_altura(5000., 1000.), 800.);
        assert_eq!(limitar_altura(300., 50.), ALTURA_MIN);
        assert_eq!(limitar_altura(f32::NAN, 1000.), ALTURA_PADRAO);
    }
}
