//! "Novo agente" (port de `client/src/ui/spawn.ts`): escolhe o projeto (as pastas das salas, da mais recente para a
//! mais antiga, ou outra pasta) e o pedido, e abre o Claude Code num terminal do Escritório lá, já com o pedido. O pedido pode levar
//! anexos (até 8, de até 15 MB: copiados para `~/.local/share/escritorio-rs/anexos/<data>-<id>/` e listados no fim do
//! pedido) e ser ditado (Whisper local, `ditado.rs`; o botão só aparece com ele instalado).

use crate::modelo;
use crate::tema::Tema;
use gpui::prelude::FluentBuilder;
use gpui::StyledImage;
use gpui::{
    div, px, svg, AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, Window,
};
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use nucleo::tipos::OfficeSnapshot;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const ANEXOS_MAX: usize = 8;
pub const ANEXO_MAX_BYTES: u64 = 15 * 1024 * 1024;

/// Um arquivo escolhido para ir junto com o pedido.
pub struct AnexoNovo {
    pub caminho: PathBuf,
    pub nome: String,
    pub tamanho: u64,
    pub imagem: Option<Arc<gpui::Image>>,
}

/// O que os botões do painel pedem a quem o mostra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcaoNovo {
    Anexar,
    /// Escolher a pasta do projeto no seletor de pastas do sistema.
    Procurar,
    Tirar(usize),
    Ditar,
    /// Liga ou desliga o Remote Control desta sessão.
    ControleRemoto,
}

/// "820 B", "12 KB", "1,5 MB"
pub fn tamanho(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{} KB", (n as f64 / 1024.).round())
    } else {
        traducao::decimal(format!("{:.1} MB", n as f64 / 1024. / 1024.))
    }
}

/// Nome seguro para gravar: só a última parte, sem controles nem separadores, sem começar com ponto (`safeFileName`).
pub fn nome_seguro(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or("");
    let trocado: String = base.chars().map(|c| if c.is_control() || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c }).collect();
    let junto = trocado.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut nome = junto.trim_start_matches(['.', ' ']).to_string();
    if nome.is_empty() {
        nome = "arquivo".into();
    }
    if nome.chars().count() > 120 {
        let ext = nome.rfind('.').filter(|i| *i > 0 && nome.len() - i <= 12).map(|i| nome[i..].to_string()).unwrap_or_default();
        let corpo: String = nome.chars().take(120 - ext.chars().count()).collect();
        nome = format!("{corpo}{ext}");
    }
    nome
}

/// A pasta dos anexos deste app (`$XDG_DATA_HOME/escritorio-rs/anexos`).
pub fn pasta_dos_anexos() -> PathBuf {
    nucleo::Config::padrao().dados.join("anexos")
}

/// Copia os anexos para uma pasta nova (700; arquivos 600), com nomes únicos. Devolve os caminhos, na ordem.
pub fn gravar_anexos(raiz: &Path, carimbo: &str, arquivos: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    if arquivos.is_empty() {
        return Ok(Vec::new());
    }
    let pasta = raiz.join(carimbo);
    std::fs::create_dir_all(&pasta).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    #[cfg(unix)]
    let _ = std::fs::set_permissions(&pasta, std::fs::Permissions::from_mode(0o700));
    let mut usados = std::collections::HashSet::new();
    let mut out = Vec::new();
    for a in arquivos {
        let mut nome = nome_seguro(&a.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
        if usados.contains(&nome.to_lowercase()) {
            let (corpo, ext) = match nome.rfind('.') {
                Some(i) if i > 0 => (nome[..i].to_string(), nome[i..].to_string()),
                _ => (nome.clone(), String::new()),
            };
            let mut n = 2;
            while usados.contains(&format!("{corpo}-{n}{ext}").to_lowercase()) {
                n += 1;
            }
            nome = format!("{corpo}-{n}{ext}");
        }
        usados.insert(nome.to_lowercase());
        let destino = pasta.join(&nome);
        let dados = std::fs::read(a).map_err(|e| trf!("não deu para ler {arquivo}: {e}", arquivo = a.display(), e))?;
        let mut op = std::fs::OpenOptions::new();
        op.write(true).create_new(true);
        #[cfg(unix)]
        op.mode(0o600);
        use std::io::Write;
        op.open(&destino).and_then(|mut f| f.write_all(&dados)).map_err(|e| e.to_string())?;
        out.push(destino);
    }
    Ok(out)
}

/// O pedido com a lista dos anexos no fim (o agente lê os arquivos pelos caminhos).
pub fn pedido_com_anexos(pedido: &str, caminhos: &[PathBuf]) -> String {
    if caminhos.is_empty() {
        return pedido.to_string();
    }
    let lista: Vec<String> = caminhos.iter().map(|p| format!("- {}", p.display())).collect();
    let cabeca = if caminhos.len() == 1 { tr!("Anexo enviado pelo Escritório (leia antes de começar):") } else { tr!("Anexos enviados pelo Escritório (leia antes de começar):") };
    let antes = if pedido.trim().is_empty() { String::new() } else { format!("{}\n\n", pedido.trim_end()) };
    format!("{antes}{cabeca}\n{}", lista.join("\n"))
}

/// "20261130-143005"
pub fn carimbo(agora: i64) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_millis_opt(agora).single().map(|d| d.format("%Y%m%d-%H%M%S").to_string()).unwrap_or_else(|| agora.to_string())
}

/// Uma pasta da lista: o nome da sala, o caminho e quando teve atividade.
pub struct Pasta {
    pub nome: String,
    pub caminho: String,
    pub ultima: i64,
}

/// As pastas das salas, da mais recente (última atividade de um agente dela) para a mais antiga.
pub fn pastas(snap: &OfficeSnapshot) -> Vec<Pasta> {
    let mut ultima: HashMap<&str, i64> = HashMap::new();
    for a in &snap.agents {
        let e = ultima.entry(a.room_id.as_str()).or_default();
        *e = (*e).max(a.last_event_at);
    }
    let mut salas: Vec<_> = snap.rooms.iter().filter(|r| nucleo::caminhos::e_absoluto(&r.path)).collect();
    salas.sort_by_key(|r| std::cmp::Reverse(ultima.get(r.id.as_str()).copied().unwrap_or(0)));
    let mut vistas = std::collections::HashSet::new();
    salas
        .into_iter()
        .filter(|r| vistas.insert(r.path.clone()))
        .map(|r| Pasta { nome: r.name.clone(), caminho: r.path.clone(), ultima: ultima.get(r.id.as_str()).copied().unwrap_or(0) })
        .collect()
}

/// "agora", "5 min", "3 h", "2 d" (vazio sem horário).
pub fn ha_quanto(at: i64, agora: i64) -> String {
    if at <= 0 {
        return String::new();
    }
    let d = (agora - at).max(0);
    if d < 60_000 {
        tr!("agora").into()
    } else if d < 3_600_000 {
        format!("{} min", d / 60_000)
    } else if d < 86_400_000 {
        format!("{} h", d / 3_600_000)
    } else {
        format!("{} d", d / 86_400_000)
    }
}

pub struct NovoAgente {
    pub escolhida: Option<String>,
    pub outra: bool,
    caminho: Option<Entity<InputState>>,
    pedido: Option<Entity<TextareaState>>,
    pub status: Option<(String, bool)>,
    pub anexos: Vec<AnexoNovo>,
    /// O Whisper deste computador (procurado ao abrir o painel); sem ele, sem botão de ditado.
    pub whisper: Option<crate::ditado::Whisper>,
    pub gravando: Option<crate::ditado::Gravacao>,
    pub transcrevendo: bool,
    pub ocupado: bool,
    /// Remote Control nesta sessão (`None` = o padrão das Configurações).
    pub controle_remoto: Option<bool>,
}

impl NovoAgente {
    pub fn novo() -> Self {
        let mut n = NovoAgente { escolhida: None, outra: false, caminho: None, pedido: None, status: None, anexos: Vec::new(), whisper: crate::ditado::whisper(), gravando: None, transcrevendo: false, ocupado: false, controle_remoto: None };
        // só para os testes na tela (o seletor de arquivos do sistema abriria fora do Xvfb)
        if let Ok(v) = std::env::var("ESCRITORIO_RS_TESTE_ANEXOS") {
            n.juntar(&v.split(':').filter(|x| !x.is_empty()).map(PathBuf::from).collect::<Vec<_>>());
        }
        n
    }

    /// Junta arquivos à lista (até 8, de até 15 MB; vazios ficam de fora).
    pub fn juntar(&mut self, caminhos: &[PathBuf]) {
        for p in caminhos {
            if self.anexos.len() >= ANEXOS_MAX {
                self.status = Some((trf!("No máximo {n} anexos por pedido.", n = ANEXOS_MAX), true));
                break;
            }
            let Ok(m) = std::fs::metadata(p) else { continue };
            if !m.is_file() || m.len() == 0 {
                continue;
            }
            let nome = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if m.len() > ANEXO_MAX_BYTES {
                self.status = Some((trf!("{nome} passa de 15 MB.", nome), true));
                continue;
            }
            let imagem = crate::conversa::tipo_de_imagem(p).and_then(|t| {
                let formato = match t {
                    "image/jpeg" => gpui::ImageFormat::Jpeg,
                    "image/gif" => gpui::ImageFormat::Gif,
                    "image/webp" => gpui::ImageFormat::Webp,
                    _ => gpui::ImageFormat::Png,
                };
                std::fs::read(p).ok().map(|b| Arc::new(gpui::Image::from_bytes(formato, b)))
            });
            self.anexos.push(AnexoNovo { caminho: p.clone(), nome, tamanho: m.len(), imagem });
        }
    }

    /// Põe o texto ditado no cursor do pedido.
    pub fn inserir_ditado(&mut self, texto: &str, window: &mut Window, cx: &mut App) {
        let Some(pedido) = self.pedido.clone() else { return };
        pedido.update(cx, |c, cx| {
            let valor = c.value().to_string();
            let r = c.selected_range();
            let (ini, fim) = (r.start.min(valor.len()), r.end.min(valor.len()));
            let (ini, fim) = if valor.is_char_boundary(ini) && valor.is_char_boundary(fim) { (ini, fim) } else { (valor.len(), valor.len()) };
            let t = crate::ditado::com_espacos(&valor[..ini], &valor[fim..], texto);
            if !t.is_empty() {
                c.insert(&t, window, cx);
            }
            c.focus(window, cx);
        });
    }

    fn garantir_campos(&mut self, window: &mut Window, cx: &mut App) {
        if self.caminho.is_none() {
            self.caminho = Some(cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Caminho da pasta"))));
        }
        if self.pedido.is_none() {
            self.pedido = Some(cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 8).placeholder(tr!("O que o agente deve fazer (opcional)"))));
        }
    }

    /// "+ Outra pasta": o foco vai para o campo do caminho.
    pub fn focar_caminho(&self, window: &mut Window, cx: &mut App) {
        if let Some(c) = self.caminho.clone() {
            c.update(cx, |c, cx| c.focus(window, cx));
        }
    }

    /// A pasta escolhida no seletor do sistema vai para o campo do caminho (que continua lá para mexer à mão).
    pub fn usar_pasta(&mut self, pasta: &Path, window: &mut Window, cx: &mut App) {
        self.garantir_campos(window, cx);
        self.outra = true;
        self.status = None;
        if let Some(c) = self.caminho.clone() {
            let v = pasta.to_string_lossy().to_string();
            c.update(cx, |c, cx| c.set_value(v, window, cx));
        }
    }

    /// A pasta e o pedido escolhidos (`None` se falta a pasta).
    pub fn pedido(&self, cx: &App) -> Option<(String, Option<String>)> {
        let pasta = if self.outra {
            let c = self.caminho.as_ref()?.read(cx).value().trim().to_string();
            let casa = nucleo::caminhos::casa();
            let da_casa = c.strip_prefix('~').filter(|r| r.starts_with(nucleo::caminhos::SEPARADORES)).map(|r| r[1..].to_string());
            if let Some(r) = da_casa { Path::new(&casa).join(r).to_string_lossy().into_owned() } else { c }
        } else {
            self.escolhida.clone()?
        };
        if pasta.is_empty() {
            return None;
        }
        let texto = self.pedido.as_ref().map(|p| p.read(cx).value().trim().to_string()).filter(|t| !t.is_empty());
        Some((pasta, texto))
    }

    /// O painel, ancorado embaixo do botão, à direita.
    #[allow(clippy::too_many_arguments)]
    pub fn render<V: 'static>(
        &mut self,
        snap: &OfficeSnapshot,
        agora: i64,
        t: &Tema,
        window: &mut Window,
        cx: &mut Context<V>,
        ao_escolher: impl Fn(&mut V, Option<String>, &mut Window, &mut Context<V>) + Clone + 'static,
        ao_comecar: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
        ao_fechar: impl Fn(&mut V, &mut Context<V>) + 'static,
        ao_agir: impl Fn(&mut V, AcaoNovo, &mut Window, &mut Context<V>) + Clone + 'static,
        ao_soltar: impl Fn(&mut V, Vec<PathBuf>, &mut Context<V>) + 'static,
    ) -> AnyElement {
        self.garantir_campos(window, cx);
        let lista = pastas(snap);
        if self.escolhida.is_none() && !self.outra {
            self.escolhida = lista.first().map(|p| p.caminho.clone());
        }
        let casa = snap.meta.casa.clone().or_else(|| Some(nucleo::caminhos::casa()));
        let rotulo = |s: &str| div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(t.apagado).child(s.to_string());
        let itens: Vec<AnyElement> = lista
            .iter()
            .map(|p| {
                let on = !self.outra && self.escolhida.as_deref() == Some(p.caminho.as_str());
                let caminho = p.caminho.clone();
                let esc = ao_escolher.clone();
                div()
                    .id(SharedString::from(format!("pasta:{}", p.caminho)))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .when(on, |d| d.bg(t.selecionado))
                    .hover(|d| d.bg(t.hover))
                    .on_click(cx.listener(move |v, _, w, cx| esc(v, Some(caminho.clone()), w, cx)))
                    .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(p.nome.clone()))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(t.apagado).child(modelo::caminho_curto(&p.caminho, casa.as_deref())))
                    .child(div().flex_none().text_size(px(11.5)).text_color(t.fraco).child(ha_quanto(p.ultima, agora)))
                    .into_any_element()
            })
            .collect();
        let esc_outra = ao_escolher.clone();
        let (procurar1, procurar2) = (ao_agir.clone(), ao_agir.clone());
        let link = |id: &'static str, texto: &'static str| div().id(id).flex_none().px(px(8.)).py(px(4.)).rounded(px(6.)).text_color(t.destaque).hover(|d| d.bg(t.hover)).child(texto);
        let caminho = self.caminho.clone().expect("criado acima");
        let pedido = self.pedido.clone().expect("criado acima");
        div()
            .id("novo-agente")
            .absolute()
            .top(px(46.))
            .right(px(6.))
            .w(px(420.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(14.))
            .rounded(px(8.))
            .border_1()
            .border_color(t.linha_forte)
            .bg(t.elevado)
            .shadow_lg()
            .text_size(px(13.))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .drag_over::<gpui::ExternalPaths>(|s, _, _, _| s.bg(gpui::rgba(0xffffff0a)))
            .on_drop(cx.listener(move |v, p: &gpui::ExternalPaths, _, cx| ao_soltar(v, p.paths().to_vec(), cx)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(div().flex_1().text_size(px(15.)).font_weight(FontWeight::BOLD).child(tr!("Novo agente")))
                    .child(
                        div()
                            .id("novo-fechar")
                            .size(px(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .hover(|d| d.bg(t.hover))
                            .on_click(cx.listener(move |v, _, _, cx| ao_fechar(v, cx)))
                            .child(svg().path("icons/x.svg").size(px(14.)).text_color(t.fraco)),
                    ),
            )
            .child(rotulo(tr!("Projeto")))
            .child(div().id("novo-pastas").flex().flex_col().max_h(px(220.)).overflow_y_scroll().children(itens))
            // outra pasta: o seletor de pastas do sistema, ou o caminho digitado
            .child(if self.outra {
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(div().flex_1().min_w_0().px(px(8.)).py(px(4.)).rounded(px(6.)).border_1().border_color(t.linha).child(Input::new(&caminho).appearance(false).bordered(false)))
                    .child(link("novo-procurar", tr!("Procurar…")).on_click(cx.listener(move |v, _, w, cx| procurar1(v, AcaoNovo::Procurar, w, cx))))
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .items_center()
                    .child(link("novo-outra", tr!("+ Outra pasta…")).on_click(cx.listener(move |v, _, w, cx| procurar2(v, AcaoNovo::Procurar, w, cx))))
                    .child(div().flex_1())
                    .child(link("novo-digitar", tr!("Digitar o caminho")).text_size(px(12.)).on_click(cx.listener(move |v, _, w, cx| esc_outra(v, None, w, cx))))
                    .into_any_element()
            })
            .child(rotulo(tr!("Pedido")))
            .child(div().px(px(8.)).py(px(6.)).rounded(px(6.)).border_1().border_color(t.linha).child(Textarea::new(&pedido).appearance(false).bordered(false)))
            .child({
                let botao = |id: &'static str, icone: &'static str, texto: String, aceso: bool| {
                    div()
                        .id(id)
                        .flex_1()
                        .h(px(30.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(6.))
                        .rounded(px(6.))
                        .bg(if aceso { t.selecionado } else { t.el_fundo })
                        .hover(|d| d.bg(t.el_hover))
                        .child(svg().path(format!("icons/{icone}.svg")).size(px(14.)).text_color(if aceso { t.erro } else { t.fraco }))
                        .child(texto)
                };
                let (a1, a2) = (ao_agir.clone(), ao_agir.clone());
                div()
                    .flex()
                    .gap(px(8.))
                    .when(self.whisper.is_some(), |d| {
                        let rotulo = match (&self.gravando, self.transcrevendo) {
                            (Some(g), _) => trf!("Parar {tempo}", tempo = crate::ditado::tempo(g.inicio.elapsed())),
                            (None, true) => tr!("Transcrevendo…").to_string(),
                            (None, false) => tr!("Ditar").to_string(),
                        };
                        d.child(botao("novo-ditar", "mic", rotulo, self.gravando.is_some()).on_click(cx.listener(move |v, _, w, cx| a1(v, AcaoNovo::Ditar, w, cx))))
                    })
                    .child(botao("novo-anexar", "paperclip", tr!("Anexar").into(), false).on_click(cx.listener(move |v, _, w, cx| a2(v, AcaoNovo::Anexar, w, cx))))
            })
            .when(!self.anexos.is_empty(), |d| {
                d.child(div().flex().flex_col().gap(px(2.)).children(self.anexos.iter().enumerate().map(|(i, a)| {
                    let tirar = ao_agir.clone();
                    let ext: String = a.nome.rsplit('.').next().filter(|e| *e != a.nome).unwrap_or("arq").chars().take(4).collect::<String>().to_uppercase();
                    div()
                        .id(SharedString::from(format!("novo-anexo:{i}")))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(4.))
                        .py(px(3.))
                        .rounded(px(6.))
                        .hover(|d| d.bg(t.hover))
                        .child(match &a.imagem {
                            Some(img) => gpui::img(img.clone()).size(px(32.)).rounded(px(5.)).object_fit(gpui::ObjectFit::Cover).into_any_element(),
                            None => div().size(px(32.)).flex_none().flex().items_center().justify_center().rounded(px(5.)).bg(t.el_fundo).text_size(px(9.)).font_weight(FontWeight::SEMIBOLD).text_color(t.apagado).child(ext).into_any_element(),
                        })
                        .child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).child(a.nome.clone()))
                        .child(div().flex_none().text_size(px(11.)).text_color(t.fraco).child(tamanho(a.tamanho)))
                        .child(
                            div()
                                .id(SharedString::from(format!("novo-tirar:{i}")))
                                .size(px(22.))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(5.))
                                .hover(|d| d.bg(t.el_hover))
                                .on_click(cx.listener(move |v, _, w, cx| tirar(v, AcaoNovo::Tirar(i), w, cx)))
                                .child(svg().path("icons/x.svg").size(px(12.)).text_color(t.fraco)),
                        )
                })))
            })
            .child({
                let remoto = self.controle_remoto.unwrap_or(crate::preferencias::Preferencias::global(cx).controle_remoto);
                let alternar = ao_agir.clone();
                div()
                    .id("novo-remoto")
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(4.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .hover(|d| d.bg(t.hover))
                    .on_click(cx.listener(move |v, _, w, cx| alternar(v, AcaoNovo::ControleRemoto, w, cx)))
                    .child(crate::configuracoes::trilho(remoto, t))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(tr!("Acesso pelo celular (Remote Control)")))
                            .child(div().text_size(px(11.5)).text_color(t.apagado).child(tr!("Continue a conversa pelo app Claude no celular ou em claude.ai/code. Quem conecta é o Claude Code."))),
                    )
            })
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(t.apagado)
                    .child(tr!("Abre o Claude Code no Escritório (no terminal ou na conversa, como escolhido nas Configurações), na pasta escolhida, já com o pedido. Anexos vão para ~/.local/share/escritorio-rs/anexos e o pedido leva os caminhos.")),
            )
            .children(self.status.clone().map(|(s, erro)| div().text_size(px(12.)).text_color(if erro { t.erro } else { t.apagado }).child(s)))
            .child(
                div().flex().justify_end().child(
                    div()
                        .id("novo-comecar")
                        .h(px(28.))
                        .px(px(14.))
                        .flex()
                        .items_center()
                        .rounded(px(6.))
                        .bg(t.selecionado)
                        .hover(|d| d.bg(t.el_hover))
                        .font_weight(FontWeight::SEMIBOLD)
                        .on_click(cx.listener(move |v, _, w, cx| ao_comecar(v, w, cx)))
                        .child(tr!("Começar")),
                ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn anexos_no_pedido() {
        assert_eq!(tamanho(820), "820 B");
        assert_eq!(tamanho(12 * 1024 + 100), "12 KB");
        assert_eq!(tamanho(1536 * 1024), "1,5 MB");
        assert_eq!(nome_seguro("../a/.oculto:x.png"), "oculto_x.png");
        assert_eq!(nome_seguro("   "), "arquivo");
        let p = pedido_com_anexos("arrumar o login", &[PathBuf::from("/a/b.png")]);
        assert_eq!(p, "arrumar o login\n\nAnexo enviado pelo Escritório (leia antes de começar):\n- /a/b.png");
        assert_eq!(pedido_com_anexos("", &[PathBuf::from("/a"), PathBuf::from("/b")]), "Anexos enviados pelo Escritório (leia antes de começar):\n- /a\n- /b");
        let raiz = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/teste/anexos-teste");
        let _ = std::fs::remove_dir_all(&raiz);
        std::fs::create_dir_all(&raiz).unwrap();
        let (a, b) = (raiz.join("x.txt"), raiz.join("sub-x.txt"));
        std::fs::write(&a, "1").unwrap();
        std::fs::create_dir_all(raiz.join("sub")).unwrap();
        let b2 = raiz.join("sub").join("x.txt");
        std::fs::write(&b2, "2").unwrap();
        let _ = b;
        let g = gravar_anexos(&raiz.join("out"), "20261130-120000-abc", &[a, b2]).unwrap();
        assert_eq!(g[0].file_name().unwrap(), "x.txt");
        assert_eq!(g[1].file_name().unwrap(), "x-2.txt");
        assert_eq!(std::fs::read_to_string(&g[1]).unwrap(), "2");
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn ha_quanto_curto() {
        assert_eq!(ha_quanto(0, 10), "");
        assert_eq!(ha_quanto(1, 30_000), "agora");
        assert_eq!(ha_quanto(1, 5 * 60_000 + 1), "5 min");
        assert_eq!(ha_quanto(1, 3 * 3_600_000 + 1), "3 h");
    }
}
