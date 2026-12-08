//! "Clonar repositório…" (no "+" da barra lateral e no menu de um projeto vazio, onde o clone entra): a caixa pede o
//! endereço (https ou ssh) e a pasta onde salvar (a última usada, guardada ao lado do `interface.json`; o botão abre o
//! seletor de pastas), com o nome da pasta tirado do endereço (dá para mudar). Avisa se o destino já existe e não está
//! vazio. O `git clone --progress` roda numa tarefa de fundo (`ide/git_clonar.rs`) com o progresso na caixa e o botão
//! de cancelar (o git é encerrado pelo PID e a pasta que ele criou vai para a lixeira). No fim, a pasta vira projeto
//! fixo e abre. Nada roda sem o clique.

use super::*;
use crate::ide::git_clonar::{self as gc, Fim};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// O arquivo com a última pasta onde um clone foi salvo (ao lado do `interface.json`).
const ARQUIVO: &str = "clonar.json";

/// A caixa de clonar aberta.
pub(super) struct Clonar {
    pub url: Entity<InputState>,
    pub pasta: Entity<InputState>,
    pub nome: Entity<InputState>,
    /// O nome que o endereço sugeriu por último: enquanto o campo tem ele, o endereço novo troca o nome.
    nome_sugerido: String,
    /// O projeto vazio onde o clone entra.
    pub vazio: Option<String>,
    /// O clone rodando: o progresso e o que o cancela.
    pub rodando: Option<(String, Arc<AtomicBool>)>,
    /// O último erro (o título e a saída do git) ou o aviso do cancelamento.
    pub erro: Option<(String, String)>,
    /// A pasta escolhida no seletor, para o campo no próximo desenho (precisa da janela).
    escolhida: Option<String>,
    _subs: Vec<Subscription>,
}

/// A pasta onde o último clone foi salvo (ou a pasta pessoal).
fn ultima_pasta(arq: &Path) -> String {
    let lida = std::fs::read_to_string(arq).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|v| v.get("pasta").and_then(|p| p.as_str()).map(str::to_string));
    lida.filter(|p| !p.trim().is_empty()).unwrap_or_else(|| std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_default())
}

fn guardar_pasta(arq: &Path, pasta: &str) {
    if let Some(d) = arq.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(arq, serde_json::json!({ "pasta": pasta }).to_string());
}

impl Principal {
    fn arquivo_clonar(&self) -> PathBuf {
        self.arquivo_interface.with_file_name(ARQUIVO)
    }

    /// Abre a caixa (`vazio`: o clone entra neste projeto vazio).
    pub(super) fn abrir_clonar(&mut self, vazio: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        if self.clonar.is_some() {
            return;
        }
        let pasta_inicial = ultima_pasta(&self.arquivo_clonar());
        let url = cx.new(|cx| {
            let c = InputState::new(window, cx).placeholder(tr!("https://… ou git@…:…/repositorio.git"));
            c.focus(window, cx);
            c
        });
        let pasta = cx.new(|cx| {
            let mut c = InputState::new(window, cx);
            c.set_value(pasta_inicial, window, cx);
            c
        });
        let nome = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("nome-da-pasta")));
        let mut subs = Vec::new();
        // o endereço sugere o nome da pasta (enquanto o nome é o sugerido)
        subs.push(cx.subscribe_in(&url, window, |this: &mut Principal, campo, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => {
                let novo = gc::nome_da_url(campo.read(cx).value().as_ref());
                if let Some(c) = this.clonar.as_mut() {
                    let atual = c.nome.read(cx).value().to_string();
                    if atual == c.nome_sugerido && atual != novo {
                        c.nome_sugerido = novo.clone();
                        c.nome.update(cx, |n, cx| n.set_value(novo, window, cx));
                    }
                }
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.comecar_clone(cx),
            _ => {}
        }));
        for campo in [&pasta, &nome] {
            subs.push(cx.subscribe_in(campo, window, |this: &mut Principal, _, ev: &InputEvent, _, cx| match ev {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => this.comecar_clone(cx),
                _ => {}
            }));
        }
        self.clonar = Some(Clonar { url, pasta, nome, nome_sugerido: String::new(), vazio, rodando: None, erro: None, escolhida: None, _subs: subs });
        cx.notify();
    }

    /// O destino do clone (a pasta e o nome), se os dois valem.
    fn destino_do_clone(&self, cx: &gpui::App) -> Option<PathBuf> {
        let c = self.clonar.as_ref()?;
        let pasta = c.pasta.read(cx).value().trim().to_string();
        let nome = c.nome.read(cx).value().trim().to_string();
        (!pasta.is_empty() && gc::nome_de_pasta_valido(&nome)).then(|| PathBuf::from(pasta).join(nome))
    }

    pub(super) fn pode_clonar(&self, cx: &gpui::App) -> bool {
        let Some(c) = self.clonar.as_ref() else { return false };
        c.rodando.is_none() && !c.url.read(cx).value().trim().is_empty() && self.destino_do_clone(cx).is_some_and(|d| !gc::pasta_ocupada(&d))
    }

    /// O botão de escolher a pasta: o seletor do sistema.
    fn escolher_pasta_do_clone(&mut self, cx: &mut Context<Self>) {
        let escolha = cx.prompt_for_paths(gpui::PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(tr!("Escolher").into()) });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(pastas))) = escolha.await else { return };
            let Some(p) = pastas.into_iter().next() else { return };
            let _ = this.update(cx, |p_: &mut Principal, cx| {
                if let Some(c) = p_.clonar.as_mut() {
                    c.escolhida = Some(super::menus::pasta_escolhida(&p));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// "Clonar": guarda a pasta, roda o clone em fundo com o progresso e, no fim, fixa e abre o projeto.
    pub(super) fn comecar_clone(&mut self, cx: &mut Context<Self>) {
        if !self.pode_clonar(cx) {
            return;
        }
        let Some(destino) = self.destino_do_clone(cx) else { return };
        let Some(c) = self.clonar.as_mut() else { return };
        let url = c.url.read(cx).value().trim().to_string();
        let pasta = c.pasta.read(cx).value().trim().to_string();
        let cancelar = Arc::new(AtomicBool::new(false));
        c.rodando = Some((tr!("Começando…").into(), cancelar.clone()));
        c.erro = None;
        guardar_pasta(&self.arquivo_clonar(), &pasta);
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<gc::Progresso>();
        let d2 = destino.clone();
        let tarefa = cx.background_executor().spawn(async move {
            gc::clonar(
                &url,
                &d2,
                move |p| {
                    let _ = tx.unbounded_send(p);
                },
                &cancelar,
            )
        });
        cx.spawn(async move |this, cx| {
            use futures::StreamExt;
            while let Some(p) = rx.next().await {
                let ok = this.update(cx, |p_: &mut Principal, cx| {
                    if let Some((texto, _)) = p_.clonar.as_mut().and_then(|c| c.rodando.as_mut()) {
                        *texto = p.texto();
                        cx.notify();
                    }
                });
                if ok.is_err() {
                    break;
                }
            }
            let r = tarefa.await;
            let _ = this.update(cx, |p_: &mut Principal, cx| p_.fim_do_clone(destino, r, cx));
        })
        .detach();
        cx.notify();
    }

    fn fim_do_clone(&mut self, destino: PathBuf, r: Result<Fim, crate::ide::git_acoes::Falha>, cx: &mut Context<Self>) {
        let Some(c) = self.clonar.as_mut() else { return };
        c.rodando = None;
        match r {
            Ok(Fim::Clonado) => {
                let vazio = c.vazio.clone();
                self.clonar = None;
                let pasta = super::menus::pasta_escolhida(&destino);
                if let Some(v) = vazio.filter(|v| self.vazios.iter().any(|x| x.id == *v)) {
                    let id = nucleo::modelo::salas::normalize_cwd(&pasta);
                    crate::vazios::mover_sala(&mut self.vazios, &id, Some(&v));
                    self.recolhidas.remove(&v);
                    self.gravar_vazios(cx);
                    self.gravar_interface();
                }
                self.fixar_pasta(pasta, true, cx);
            }
            Ok(Fim::Cancelado) => c.erro = Some((tr!("Clone cancelado: o que ele tinha baixado foi para a lixeira.").into(), String::new())),
            Err(e) => c.erro = Some((gc::titulo(&e), e.saida)),
        }
        cx.notify();
    }

    /// Cancelar: com o clone rodando, encerra o git (a caixa fica, com o aviso); parado, fecha a caixa.
    fn cancelar_clone(&mut self, cx: &mut Context<Self>) {
        match self.clonar.as_ref().and_then(|c| c.rodando.as_ref()) {
            Some((_, cancelar)) => cancelar.store(true, Ordering::Relaxed),
            None => self.clonar = None,
        }
        cx.notify();
    }

    pub(super) fn render_clonar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some(c) = self.clonar.as_mut()
            && let Some(p) = c.escolhida.take()
        {
            c.pasta.update(cx, |c, cx| c.set_value(p, window, cx));
        }
        let c = self.clonar.as_ref()?;
        let t = Tema::global(cx).clone();
        let pequeno = px(12.);
        let destino = self.destino_do_clone(cx);
        let ocupada = destino.as_ref().is_some_and(|d| gc::pasta_ocupada(d));
        let pode = self.pode_clonar(cx);
        let rodando = c.rodando.as_ref().map(|(t, _)| t.clone());
        let rotulo = |s: &'static str| div().text_size(pequeno).text_color(t.apagado).child(s);
        let botao = |id: &'static str| div().id(id).debug_selector(move || id.to_string()).h(px(28.)).px(px(12.)).flex().items_center().gap(px(6.)).rounded(px(6.)).bg(t.el_fundo).hover(|d| d.bg(t.el_hover));
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_start()
                .justify_center()
                .pt(px(80.))
                .bg(gpui::rgba(0x00000040))
                .occlude()
                .child(
                    div()
                        .id("clonar")
                        .debug_selector(|| "clonar".into())
                        .w(px(480.))
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .p(px(16.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(t.linha_forte)
                        .bg(t.elevado)
                        .shadow_lg()
                        .text_size(px(13.))
                        .text_color(t.texto)
                        .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                            if e.keystroke.key == "escape" {
                                this.cancelar_clone(cx);
                                cx.stop_propagation();
                            }
                        }))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(tr!("Clonar repositório")))
                        .child(rotulo(tr!("Endereço do repositório (https ou ssh)")))
                        .child(div().debug_selector(|| "clonar-url".into()).child(Input::new(&c.url)))
                        .child(rotulo(tr!("Salvar em")))
                        .child(
                            div()
                                .flex()
                                .gap(px(6.))
                                .child(div().flex_1().min_w_0().debug_selector(|| "clonar-pasta".into()).child(Input::new(&c.pasta)))
                                .child(
                                    botao("clonar-escolher")
                                        .flex_none()
                                        .tooltip(crate::dica::dica(tr!("Escolher a pasta")))
                                        .when(rodando.is_none(), |d| d.on_click(cx.listener(|this, _, _, cx| this.escolher_pasta_do_clone(cx))))
                                        .child(icone("folder-open").size(px(14.)).text_color(t.apagado)),
                                ),
                        )
                        .child(rotulo(tr!("Nome da pasta")))
                        .child(div().debug_selector(|| "clonar-nome".into()).child(Input::new(&c.nome)))
                        .children(destino.as_ref().map(|d| {
                            let texto = if ocupada { trf!("A pasta {pasta} já existe e não está vazia: escolha outro nome ou outra pasta.", pasta = d.display()) } else { trf!("O projeto fica em {pasta}", pasta = d.display()) };
                            div().debug_selector(|| "clonar-destino".into()).text_size(pequeno).text_color(if ocupada { t.erro } else { t.apagado }).child(texto)
                        }))
                        .children(rodando.clone().map(|p| {
                            div()
                                .debug_selector(|| "clonar-progresso".into())
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .text_size(pequeno)
                                .text_color(t.apagado)
                                .child(icone("loader-circle").size(px(12.)).text_color(t.apagado).with_animation("clonar-girando", Animation::new(Duration::from_secs(1)).repeat(), |s, d| s.with_transformation(gpui::Transformation::rotate(gpui::percentage(d)))))
                                .child(p)
                        }))
                        .children(c.erro.clone().map(|(titulo, saida)| {
                            div()
                                .debug_selector(|| "clonar-erro".into())
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .p(px(8.))
                                .rounded(px(6.))
                                .border_1()
                                .border_color(t.erro.opacity(0.6))
                                .bg(t.erro.opacity(0.08))
                                .text_size(pequeno)
                                .child(div().text_color(t.texto).child(titulo))
                                .when(!saida.is_empty(), |d| d.child(div().id("clonar-erro-saida").max_h(px(120.)).overflow_y_scroll().font_family(SharedString::from(t.fontes.editor.clone())).text_size(px(11.)).text_color(t.apagado).child(saida)))
                        }))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(6.))
                                .mt(px(4.))
                                .child(botao("clonar-cancelar").on_click(cx.listener(|this, _, _, cx| this.cancelar_clone(cx))).child(if rodando.is_some() { tr!("Cancelar o clone") } else { tr!("Fechar") }))
                                .child(
                                    botao("clonar-sim")
                                        .text_color(if pode { t.texto } else { t.apagado })
                                        .when(pode, |d| d.on_click(cx.listener(|this, _, _, cx| this.comecar_clone(cx))))
                                        .child(icone("download").size(px(13.)).text_color(if pode { t.texto } else { t.apagado }))
                                        .child(tr!("Clonar")),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
}
