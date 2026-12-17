//! Os painéis dos comandos dentro da conversa nativa, como os da extensão do VS Code: `/mcp` (ver, ligar, reconectar e
//! entrar na conta de um servidor), `/status`, `/memory`, `/hooks`, `/skills`, `/permissions`, `/export` e `/btw`. Cada um
//! pergunta ao Claude Code da sessão pelo canal dela (`sessoes::Pergunta`) e mostra a resposta num cartão em cima da
//! caixa. Quem conecta, guarda a conta e grava a configuração é o Claude Code, num clique seu; o app não lê nem guarda
//! chave nenhuma. As leituras das respostas estão em `nativo_paineis.rs`; as mudanças, os plugins e a volta a uma
//! mensagem, em `paineis/edicao.rs`.

mod edicao;
pub(super) use edicao::texto_para;

use super::*;
use crate::nativo_paineis::{self as np, AoClicar, EntradaMcp, EstadoMcp, Grupo, Painel, ServidorMcp};
use gpui_kit::component::input::{Input, InputState};
use serde_json::Value;
use sessoes::{Edicao, Pergunta};
use std::time::Duration;

/// De quanto em quanto a lista se relê com um servidor conectando ou com a entrada na conta aberta no navegador.
const RELER: Duration = Duration::from_secs(2);
/// Quantas releituras seguidas, no máximo (a entrada na conta espera uns 5 minutos).
const RELEITURAS: u32 = 150;
/// Onde se ligam os conectores da conta do claude.ai.
const CONECTORES: &str = "https://claude.ai/customize/connectors";

#[derive(Debug, PartialEq)]
enum Dados {
    Nada,
    Mcp(Vec<ServidorMcp>),
    Grupos(Vec<Grupo>, Option<String>),
    /// As suas mensagens (o id e o texto), para voltar a uma.
    Mensagens(Vec<(String, String)>),
    Exportada { texto: String, nome: String },
    Resposta(Option<String>),
}

pub(super) struct PainelAberto {
    qual: Painel,
    /// O terminal da sessão que respondeu: noutra sessão, o painel some.
    pty: String,
    /// A vez do painel: a resposta de um que já fechou não entra neste.
    vez: u64,
    dados: Dados,
    lendo: bool,
    erro: Option<String>,
    /// "Copiado", "Salvo em …".
    feito: Option<String>,
    /// `/btw`: a pergunta.
    pergunta: String,
    /// `/mcp`: o servidor aberto e o que está sendo feito nele.
    servidor: Option<String>,
    fazendo: Option<&'static str>,
    /// A entrada na conta aberta no navegador: o servidor e o endereço.
    entrando: Option<(String, String)>,
    /// O campo do endereço de volta (quando a página do navegador não abre).
    campo: Option<(Entity<InputState>, Subscription)>,
    relendo: bool,
    releituras: u32,
    rolagem: gpui::ScrollHandle,
    // ---- as mudanças (`paineis/edicao.rs`)
    /// A linha com as escolhas à vista (o grupo e a posição). No servidor MCP aberto, "Tirar" esperando a confirmação.
    expandida: Option<(usize, usize)>,
    forma: Option<edicao::FormaAberta>,
    /// Os eventos que aceitam hook.
    eventos: Vec<crate::nativo_formas::Evento>,
    /// O comando que uma loja quer rodar, esperando você aceitar, e a instalação que ele completa.
    aceite: Option<(String, Edicao)>,
    falta: Option<edicao::Falta>,
    lojas: Option<edicao::LojasAbertas>,
    volta: Option<edicao::VoltaAberta>,
    /// O estilo de resposta escolhido agora.
    estilo: Option<String>,
}

impl PainelAberto {
    /// Numa tela de dentro (o Esc volta para a lista).
    fn dentro(&self) -> bool {
        self.servidor.is_some() || self.forma.is_some() || self.aceite.is_some() || self.lojas.is_some() || self.volta.is_some()
    }

    fn titulo(&self) -> String {
        if let Some(f) = &self.forma {
            return f.qual.titulo().into();
        }
        if self.aceite.is_some() || self.lojas.is_some() {
            return tr!("Instalar um plugin").into();
        }
        self.servidor.clone().unwrap_or_else(|| titulo(self.qual).to_string())
    }

    fn servidor_aberto(&self) -> Option<&ServidorMcp> {
        let nome = self.servidor.as_ref()?;
        match &self.dados {
            Dados::Mcp(v) => v.iter().find(|s| s.nome == *nome),
            _ => None,
        }
    }
}

fn titulo(p: Painel) -> &'static str {
    match p {
        Painel::Mcp => tr!("Servidores MCP"),
        Painel::Situacao => tr!("Situação da sessão"),
        Painel::Memoria => tr!("Memória"),
        Painel::Hooks => tr!("Hooks"),
        Painel::Skills => tr!("Skills"),
        Painel::Permissoes => tr!("Permissões"),
        Painel::Exportar => tr!("Exportar a conversa"),
        Painel::DeLado => tr!("Pergunta de lado"),
        Painel::Plugins => tr!("Plugins"),
        Painel::Voltar => tr!("Voltar a uma mensagem"),
        Painel::Sandbox => tr!("Sandbox"),
        Painel::Estilos => tr!("Estilo das respostas"),
    }
}

fn vazio(p: Painel) -> &'static str {
    match p {
        Painel::Mcp => tr!("Nenhum servidor MCP nesta sessão."),
        Painel::Hooks => tr!("Nenhum hook nesta sessão."),
        Painel::Skills => tr!("Nenhuma skill nesta sessão."),
        Painel::Plugins => tr!("Nenhum plugin instalado."),
        _ => tr!("Nada para mostrar."),
    }
}

/// Só um endereço da web vai para o navegador.
fn da_web(u: &str) -> bool {
    u.starts_with("https://") || u.starts_with("http://")
}

impl Conversa {
    /// Abre o painel (ou o relê, se já for ele) e faz a pergunta dele ao Claude Code.
    pub(super) fn abrir_painel(&mut self, qual: Painel, pergunta: String, cx: &mut Context<Self>) {
        let Some((pty, _)) = self.nativa() else { return };
        self.vez_painel += 1;
        self.comando_aberto = Some(PainelAberto {
            qual,
            pty,
            vez: self.vez_painel,
            dados: Dados::Nada,
            lendo: true,
            erro: None,
            feito: None,
            pergunta,
            servidor: None,
            fazendo: None,
            entrando: None,
            campo: None,
            relendo: false,
            releituras: 0,
            rolagem: gpui::ScrollHandle::new(),
            expandida: None,
            forma: None,
            eventos: Vec::new(),
            aceite: None,
            falta: None,
            lojas: None,
            volta: None,
            estilo: None,
        });
        self.ler_painel(cx);
    }

    pub(super) fn fechar_painel(&mut self, cx: &mut Context<Self>) -> bool {
        let tinha = self.comando_aberto.take().is_some();
        if tinha {
            cx.notify();
        }
        tinha
    }

    /// O Esc no painel: volta da tela de dentro (o servidor, o formulário, a loja) para a de antes; na lista, fecha.
    pub(super) fn esc_do_painel(&mut self, cx: &mut Context<Self>) -> bool {
        match self.comando_aberto.as_mut() {
            Some(p) if p.dentro() => {
                p.erro = None;
                p.expandida = None;
                if p.aceite.take().is_none() && p.forma.take().is_none() && p.lojas.take().is_none() && p.volta.take().is_none() {
                    p.servidor = None;
                    p.campo = None;
                }
                cx.notify();
                true
            }
            Some(_) => self.fechar_painel(cx),
            None => false,
        }
    }

    /// Pergunta ao Claude Code fora da janela; a resposta só entra se o painel ainda for o mesmo.
    fn perguntar_no_painel(&self, p: Pergunta, cx: &mut Context<Self>, f: impl FnOnce(&mut Conversa, Result<Value, String>, &mut Context<Conversa>) + 'static) {
        let Some((id, s)) = self.nativa() else { return };
        let Some(vez) = self.comando_aberto.as_ref().map(|p| p.vez) else { return };
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { s.perguntar(&id, p) }).await;
            let _ = this.update(cx, |c: &mut Conversa, cx| {
                if c.comando_aberto.as_ref().is_some_and(|p| p.vez == vez) {
                    f(c, r.map_err(|e| e.mensagem), cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// (Re)lê o que o painel mostra.
    fn ler_painel(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.comando_aberto.as_mut() else { return };
        p.lendo = true;
        let qual = p.qual;
        if qual == Painel::Voltar {
            let m = self.mensagens_para_voltar();
            if let Some(p) = self.comando_aberto.as_mut() {
                p.dados = Dados::Mensagens(m);
                p.lendo = false;
            }
            cx.notify();
            return;
        }
        if qual == Painel::Plugins {
            self.ler_plugins(cx);
            return;
        }
        let pergunta = match qual {
            Painel::Mcp => Pergunta::Mcp,
            Painel::Situacao => Pergunta::Situacao,
            Painel::Memoria => Pergunta::Memoria,
            Painel::Hooks => Pergunta::Hooks,
            Painel::Skills => Pergunta::Skills,
            Painel::Permissoes => Pergunta::Permissoes,
            Painel::Exportar => Pergunta::Exportar,
            Painel::DeLado => Pergunta::DeLado(p.pergunta.clone()),
            Painel::Sandbox => Pergunta::Sandbox,
            Painel::Estilos => Pergunta::Estilos,
            Painel::Voltar | Painel::Plugins => return,
        };
        self.perguntar_no_painel(pergunta, cx, move |c, r, cx| {
            let a_mais = match (qual, c.nativa()) {
                (Painel::Permissoes, Some((id, s))) => s.pastas_a_mais(&id),
                _ => Vec::new(),
            };
            let Some(p) = c.comando_aberto.as_mut() else { return };
            p.lendo = false;
            match r {
                Err(e) => p.erro = Some(e),
                Ok(v) => {
                    p.dados = match qual {
                        Painel::Mcp => Dados::Mcp(np::servidores_mcp(&v)),
                        Painel::Situacao => Dados::Grupos(np::situacao(&v), None),
                        Painel::Memoria => Dados::Grupos(np::memoria(&v), None),
                        Painel::Hooks => {
                            p.eventos = np::eventos_de_hook(&v);
                            Dados::Grupos(np::hooks(&v), np::aviso_dos_hooks(&v).map(String::from))
                        }
                        Painel::Skills => Dados::Grupos(np::skills(&v), None),
                        Painel::Permissoes => Dados::Grupos(np::permissoes(&v, &a_mais), None),
                        Painel::Exportar => match np::exportada(&v) {
                            Some((texto, nome)) => Dados::Exportada { texto, nome },
                            None => Dados::Grupos(Vec::new(), None),
                        },
                        Painel::DeLado => Dados::Resposta(np::resposta_de_lado(&v)),
                        Painel::Sandbox => {
                            let (g, aviso) = np::sandbox(&v);
                            Dados::Grupos(g, aviso)
                        }
                        Painel::Estilos => Dados::Grupos(np::estilos(&v, p.estilo.as_deref()), None),
                        Painel::Voltar | Painel::Plugins => Dados::Nada,
                    };
                    c.depois_de_ler_mcp(cx);
                }
            }
        });
        cx.notify();
    }

    /// Os plugins instalados e as lojas, pelo `claude plugin` (as listas não vêm pelo canal da sessão).
    fn ler_plugins(&mut self, cx: &mut Context<Self>) {
        let Some((id, s)) = self.nativa() else { return };
        let Some(vez) = self.comando_aberto.as_ref().map(|p| p.vez) else { return };
        let pasta = self.cwd.clone().or_else(|| self.pty.as_ref().map(|p| p.cwd.clone())).unwrap_or_default();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_executor()
                .spawn(async move {
                    let instalados = s.editar(&id, &Edicao::Plugins { lojas: false })?;
                    // sem as lojas, os instalados já servem
                    let lojas = s.editar(&id, &Edicao::Lojas).unwrap_or(Value::Null);
                    Ok::<_, sessoes::Erro>(np::plugins(&instalados, &lojas, &pasta))
                })
                .await;
            let _ = this.update(cx, |c: &mut Conversa, cx| {
                let Some(p) = c.comando_aberto.as_mut().filter(|p| p.vez == vez) else { return };
                p.lendo = false;
                match r {
                    Ok(g) => p.dados = Dados::Grupos(g, None),
                    Err(e) => p.erro = Some(e.mensagem),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Com um servidor conectando ou a entrada na conta aberta, relê daqui a pouco; entrou na conta: avisa.
    fn depois_de_ler_mcp(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.comando_aberto.as_mut() else { return };
        let Dados::Mcp(v) = &p.dados else { return };
        if let Some((nome, _)) = &p.entrando
            && v.iter().any(|s| s.nome == *nome && s.estado == EstadoMcp::Conectado)
        {
            p.feito = Some(trf!("{nome} conectado", nome));
            p.erro = None;
            p.entrando = None;
            p.campo = None;
        }
        let espera = p.entrando.is_some() || v.iter().any(|s| s.estado == EstadoMcp::Conectando);
        if !espera {
            p.releituras = 0;
            return;
        }
        if p.relendo || p.releituras >= RELEITURAS {
            return;
        }
        p.relendo = true;
        p.releituras += 1;
        let vez = p.vez;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(RELER).await;
            let _ = this.update(cx, |c: &mut Conversa, cx| {
                let Some(p) = c.comando_aberto.as_mut().filter(|p| p.vez == vez) else { return };
                p.relendo = false;
                // com uma ação no meio, a leitura do fim dela já basta
                if p.fazendo.is_none() && !p.lendo {
                    c.ler_painel(cx);
                }
            });
        })
        .detach();
    }

    /// Uma ação num servidor MCP: mostra o que está fazendo, pede e relê a lista.
    fn acao_mcp(&mut self, fazendo: &'static str, pergunta: Pergunta, cx: &mut Context<Self>) {
        let Some(p) = self.comando_aberto.as_mut().filter(|p| p.fazendo.is_none()) else { return };
        p.fazendo = Some(fazendo);
        p.erro = None;
        p.feito = None;
        p.releituras = 0;
        let entrar = match &pergunta {
            Pergunta::McpEntrar { servidor } => Some(servidor.clone()),
            _ => None,
        };
        // com a conta recebida pelo endereço colado, falta conectar
        let conectar = match &pergunta {
            Pergunta::McpEndereco { servidor, .. } => Some(servidor.clone()),
            _ => None,
        };
        self.perguntar_no_painel(pergunta, cx, move |c, r, cx| {
            let Some(p) = c.comando_aberto.as_mut() else { return };
            p.fazendo = None;
            // a recusa pode vir como erro do pedido ou dentro da resposta
            let erro = match &r {
                Err(e) => Some(e.clone()),
                Ok(v) => v.get("error").and_then(Value::as_str).map(str::to_string),
            };
            if let Some(e) = erro {
                p.erro = Some(e);
            } else if let Some(servidor) = conectar {
                c.acao_mcp(tr!("Conectando…"), Pergunta::McpReconectar { servidor }, cx);
                return;
            } else if let (Some(servidor), Ok(v)) = (entrar, &r) {
                let url = v.get("authUrl").and_then(Value::as_str).filter(|u| da_web(u));
                // com a conta já guardada, o Claude Code entra sem o navegador
                if let Some(u) = url.filter(|_| v.get("requiresUserAction") != Some(&Value::Bool(false))) {
                    p.entrando = Some((servidor, u.to_string()));
                    crate::links_ui::abrir(u, true, None, cx);
                }
            }
            c.ler_painel(cx);
        });
        cx.notify();
    }

    fn abrir_servidor(&mut self, nome: String, cx: &mut Context<Self>) {
        if let Some(p) = self.comando_aberto.as_mut() {
            p.servidor = Some(nome);
            p.erro = None;
            p.feito = None;
            p.campo = None;
            p.expandida = None;
            p.rolagem = gpui::ScrollHandle::new();
            cx.notify();
        }
    }

    /// Um conector do claude.ai: a conexão é feita na página da conta.
    fn abrir_conectores(&mut self, servidor: String, cx: &mut Context<Self>) {
        crate::links_ui::abrir(CONECTORES, true, None, cx);
        if let Some(p) = self.comando_aberto.as_mut() {
            p.releituras = 0;
            p.entrando = Some((servidor, CONECTORES.to_string()));
        }
        self.depois_de_ler_mcp(cx);
        cx.notify();
    }

    /// O campo para colar o endereço de volta, quando a página do navegador não abriu.
    fn abrir_campo_do_endereco(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let campo = cx.new(|cx| {
            let c = InputState::new(window, cx).placeholder("http://localhost:…/callback?code=…&state=…");
            c.focus(window, cx);
            c
        });
        let sub = cx.subscribe_in(&campo, window, |this: &mut Conversa, _, ev: &InputEvent, _, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.mandar_endereco(cx);
            }
        });
        if let Some(p) = self.comando_aberto.as_mut() {
            p.campo = Some((campo, sub));
        }
        cx.notify();
    }

    fn mandar_endereco(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.comando_aberto.as_ref() else { return };
        let (Some((servidor, _)), Some((campo, _))) = (&p.entrando, &p.campo) else { return };
        let endereco = campo.read(cx).value().trim().to_string();
        if endereco.is_empty() {
            return;
        }
        self.acao_mcp(tr!("Entrando…"), Pergunta::McpEndereco { servidor: servidor.clone(), endereco }, cx);
    }

    fn clique_na_linha(&mut self, a: AoClicar, window: &mut Window, cx: &mut Context<Self>) {
        match a {
            AoClicar::Arquivo(p) => {
                if !crate::links_ui::abrir_caminho(std::path::PathBuf::from(&p), None, cx)
                    && let Some(painel) = self.comando_aberto.as_mut()
                {
                    painel.erro = Some(trf!("Não deu para abrir {p}", p));
                }
            }
            AoClicar::NaCaixa(texto) => {
                let Some(caixa) = self.caixa.clone() else { return };
                // o que você já escreveu fica: vira o pedido da skill
                let antes = caixa.read(cx).value().to_string();
                caixa.update(cx, |c, cx| {
                    c.set_value(format!("{texto}{}", antes.trim_start()), window, cx);
                    c.focus(window, cx);
                });
                self.comando_aberto = None;
                self.sug = None;
            }
            AoClicar::Fazer(a) => self.fazer(a, window, cx),
        }
        cx.notify();
    }

    fn salvar_exportada(&mut self, cx: &mut Context<Self>) {
        let Some(Dados::Exportada { texto, nome }) = self.comando_aberto.as_ref().map(|p| &p.dados) else { return };
        let (texto, nome) = (texto.clone(), nome.clone());
        let pasta = self.cwd.clone().map(std::path::PathBuf::from).or_else(crate::links_ui::casa).unwrap_or_default();
        let escolha = cx.prompt_for_new_path(&pasta, Some(&nome));
        let vez = self.comando_aberto.as_ref().map(|p| p.vez);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(destino))) = escolha.await else { return };
            let d = destino.clone();
            let r = cx.background_executor().spawn(async move { std::fs::write(&d, texto) }).await;
            let _ = this.update(cx, |c: &mut Conversa, cx| {
                let Some(p) = c.comando_aberto.as_mut().filter(|p| Some(p.vez) == vez) else { return };
                match r {
                    Ok(()) => p.feito = Some(trf!("Salvo em {onde}", onde = destino.display())),
                    Err(e) => p.erro = Some(trf!("Não deu para salvar: {e}", e)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Continua a conversa no Claude Code do terminal (o que só existe na tela dele). No meio de um turno, espera:
    /// trocar mataria a resposta.
    pub(super) fn levar_ao_terminal(&mut self, cx: &mut Context<Self>) {
        if self.estado.as_ref().is_some_and(|e| e.ocupado) {
            self.aviso = Some(tr!("Espere ele terminar o turno para trocar").into());
            cx.notify();
            return;
        }
        self.aviso = None;
        self.aviso_do_terminal = false;
        self.comando_aberto = None;
        self.trocar_modo(sessoes::ModoSessao::Terminal, cx);
    }

    // ---------------------------------------------------------------- o desenho

    pub(super) fn painel_el(&mut self, t: &Tema, c: &CoresTerm, cx: &mut Context<Self>) -> Option<AnyElement> {
        // outra sessão na conversa, ou esta encerrada: o painel era da de antes
        let atual = self.nativa().map(|(id, _)| id);
        if self.comando_aberto.as_ref().is_some_and(|p| Some(&p.pty) != atual.as_ref()) {
            self.comando_aberto = None;
        }
        let p = self.comando_aberto.as_ref()?;
        let botao_ico = |id: &'static str, icone: &'static str, dica: &'static str| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .flex_none()
                .size(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5.))
                .cursor_pointer()
                .hover(|d| d.bg(t.hover))
                .tooltip(crate::dica::dica(dica))
                .child(svg().path(SharedString::from(format!("icons/{icone}.svg"))).size(px(13.)).text_color(t.apagado))
        };
        let cabeca = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(12.))
            .pr(px(6.))
            .py(px(6.))
            .border_b_1()
            .border_color(t.linha)
            .when(p.dentro(), |d| {
                d.child(botao_ico("painel-voltar", "chevron-left", tr!("Voltar à lista")).on_click(cx.listener(|this, _, _, cx| {
                    this.esc_do_painel(cx);
                })))
            })
            .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).text_color(t.texto).child(p.titulo()))
            .children((p.lendo || p.fazendo.is_some()).then(|| div().flex_none().text_size(px(11.5)).text_color(t.apagado).child(p.fazendo.unwrap_or(tr!("Lendo…")))))
            .when(!matches!(p.qual, Painel::DeLado), |d| {
                d.child(botao_ico("painel-reler", "rotate-ccw", tr!("Ler de novo")).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(p) = this.comando_aberto.as_mut().filter(|p| !p.lendo && p.fazendo.is_none()) {
                        p.erro = None;
                        p.feito = None;
                        p.releituras = 0;
                        this.ler_painel(cx);
                    }
                })))
            })
            .child(botao_ico("painel-fechar", "x", tr!("Fechar (Esc)")).on_click(cx.listener(|this, _, _, cx| {
                this.fechar_painel(cx);
            })));
        let corpo = match &p.dados {
            _ if let Some((comando, e)) = &p.aceite => self.aceite_el(comando, e, c, t, cx),
            _ if let Some(f) = &p.forma => self.forma_el(p, f, t, cx),
            _ if let Some(l) = &p.lojas => self.lojas_el(l, t, cx),
            _ if let Some(v) = &p.volta => self.volta_el(p, v, t, cx),
            Dados::Mensagens(v) => self.mensagens_el(v, t, cx),
            Dados::Nada => div().when(p.lendo, |d| d.child(div().px(px(12.)).py(px(8.)).text_color(t.apagado).child(if p.qual == Painel::DeLado { tr!("Perguntando ao Claude…") } else { tr!("Perguntando ao Claude Code…") }))),
            Dados::Mcp(v) => match p.servidor_aberto() {
                Some(s) => self.servidor_el(p, s, t, cx),
                None if v.is_empty() => div().px(px(12.)).py(px(8.)).text_color(t.apagado).child(vazio(p.qual)),
                None => div().p(px(4.)).children(v.iter().enumerate().map(|(i, s)| {
                    let nome = s.nome.clone();
                    div()
                        .id(SharedString::from(format!("mcp:{i}")))
                        .debug_selector({
                            let n = nome.clone();
                            move || format!("mcp-servidor:{n}")
                        })
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(8.))
                        .py(px(5.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .hover(|d| d.bg(t.hover))
                        .on_click(cx.listener(move |this, _, _, cx| this.abrir_servidor(nome.clone(), cx)))
                        .child(div().flex_none().size(px(7.)).rounded_full().bg(cor_do_estado(s.estado, t)))
                        .child(div().min_w_0().truncate().text_color(if s.estado == EstadoMcp::Desligado { t.apagado } else { t.texto }).child(s.nome.clone()))
                        .child(div().flex_1().min_w_0().truncate().text_size(px(11.5)).text_color(t.apagado).child(np::escopo_em_palavras(&s.escopo)))
                        .child(div().flex_none().text_size(px(11.5)).text_color(cor_do_estado(s.estado, t)).child(s.estado.rotulo()))
                        .child(svg().path("icons/chevron-right.svg").flex_none().size(px(12.)).text_color(t.apagado))
                })),
            },
            Dados::Grupos(g, aviso) => div()
                .p(px(4.))
                .children(aviso.clone().map(|a| div().px(px(8.)).py(px(4.)).text_color(t.st_esperando).child(a)))
                .when(g.is_empty() && aviso.is_none(), |d| d.child(div().px(px(8.)).py(px(4.)).text_color(t.apagado).child(vazio(p.qual))))
                .children(g.iter().enumerate().map(|(gi, g)| self.grupo_el(gi, g, t, cx))),
            Dados::Exportada { texto, nome } => {
                let copiar = texto.clone();
                div()
                    .px(px(12.))
                    .py(px(8.))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .child(div().text_color(t.texto).child(trn!(texto.lines().count(), "{n} linha em texto", "{n} linhas em texto")))
                    .child(botao_do_aviso("exportar-copiar", tr!("Copiar"), t).on_click(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(copiar.clone()));
                        if let Some(p) = this.comando_aberto.as_mut() {
                            p.feito = Some(tr!("Copiado").into());
                        }
                        cx.notify();
                    })))
                    .child(botao_do_aviso("exportar-salvar", tr!("Salvar em arquivo…"), t).on_click(cx.listener(|this, _, _, cx| this.salvar_exportada(cx))))
                    .child(div().min_w_0().truncate().text_size(px(11.5)).text_color(t.apagado).child(nome.clone()))
            }
            Dados::Resposta(r) => div().px(px(12.)).py(px(8.)).map(|d| match r {
                Some(r) => d.text_color(c.texto).child(markdown::render_com(r, &c.md, &ctx_links())),
                None => d.text_color(t.apagado).child(tr!("O Claude não respondeu a esta pergunta.")),
            }),
        };
        // o que o Claude Code desta versão não responde: a saída é o terminal
        let sem_resposta = p.erro.is_some() && p.dados == Dados::Nada && p.qual != Painel::DeLado;
        let pe = sem_resposta.then(|| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .py(px(6.))
                .border_t_1()
                .border_color(t.linha)
                .text_size(px(11.5))
                .text_color(t.apagado)
                .child(tr!("Este comando também existe no Claude Code do terminal."))
                .child(botao_do_aviso("painel-terminal", tr!("Abrir no terminal"), t).on_click(cx.listener(|this, _, _, cx| this.levar_ao_terminal(cx))))
        });
        Some(
            div()
                .debug_selector(|| "painel-comando".into())
                .occlude()
                .mx(px(12.))
                .mt(px(8.))
                .rounded(px(8.))
                .border_1()
                .border_color(t.linha_forte)
                .bg(t.elevado)
                .font_family(SharedString::from(t.fontes.ui.clone()))
                .text_size(px(12.5))
                .flex()
                .flex_col()
                // Esc com o teclado no campo do endereço (na caixa, quem trata é `tecla_da_caixa`)
                .capture_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                    if e.keystroke.key == "escape" && this.esc_do_painel(cx) {
                        cx.stop_propagation();
                    }
                }))
                .child(cabeca)
                .when(!p.pergunta.is_empty(), |d| d.child(div().px(px(12.)).pt(px(8.)).text_color(t.apagado).child(p.pergunta.clone())))
                .children(p.erro.clone().map(|e| div().debug_selector(|| "painel-erro".into()).px(px(12.)).pt(px(6.)).text_color(t.erro).child(e)))
                .children(p.feito.clone().map(|e| div().debug_selector(|| "painel-feito".into()).px(px(12.)).pt(px(6.)).text_color(c.ok).child(e)))
                .child(div().id("painel-corpo").max_h(px(340.)).overflow_y_scroll().track_scroll(&p.rolagem).child(corpo))
                .children(self.acoes_do_pe(p, t, cx))
                .children(pe)
                .into_any_element(),
        )
    }

    fn grupo_el(&self, gi: usize, g: &Grupo, t: &Tema, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .pb(px(4.))
            .when(!g.titulo.is_empty(), |d| d.child(div().px(px(8.)).pt(px(5.)).pb(px(2.)).text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(t.apagado).child(g.titulo.clone())))
            .children(g.linhas.iter().enumerate().map(|(i, l)| {
                let clique = l.clique.clone();
                let aberta = !l.opcoes.is_empty() && self.comando_aberto.as_ref().is_some_and(|p| p.expandida == Some((gi, i)));
                let linha = div()
                    .id(SharedString::from(format!("painel-linha:{gi}:{i}")))
                    .debug_selector(move || format!("painel-linha:{gi}:{i}"))
                    .flex()
                    .items_baseline()
                    .gap(px(10.))
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(5.))
                    .child(div().flex_none().max_w(gpui::relative(0.6)).text_color(if l.apagada { t.apagado } else { t.texto }).child(l.titulo.clone()))
                    .child(div().flex_1().min_w_0().text_size(px(12.)).text_color(t.apagado).children(l.detalhe.clone()))
                    .children(l.lado.clone().map(|s| div().flex_none().text_size(px(11.5)).text_color(t.apagado).child(s)))
                    .when(!l.opcoes.is_empty(), |d| {
                        d.child(
                            div()
                                .id(SharedString::from(format!("painel-opcoes:{gi}:{i}")))
                                .debug_selector(move || format!("painel-opcoes:{gi}:{i}"))
                                .flex_none()
                                .size(px(18.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(4.))
                                .cursor_pointer()
                                .hover(|d| d.bg(t.el_hover))
                                .tooltip(crate::dica::dica(tr!("Mudar")))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if let Some(p) = this.comando_aberto.as_mut() {
                                        p.expandida = (p.expandida != Some((gi, i))).then_some((gi, i));
                                    }
                                    cx.notify();
                                }))
                                .child(svg().path(if aberta { "icons/chevron-down.svg" } else { "icons/chevron-right.svg" }).size(px(12.)).text_color(t.apagado)),
                        )
                    })
                    .when_some(clique, |d, a| d.cursor_pointer().hover(|d| d.bg(t.hover)).on_click(cx.listener(move |this, _, window, cx| this.clique_na_linha(a.clone(), window, cx))));
                div().child(linha).children(aberta.then(|| self.opcoes_el(gi, i, &l.opcoes, t, cx)))
            }))
    }

    /// Um servidor MCP: como está, os botões e as ferramentas dele.
    fn servidor_el(&self, p: &PainelAberto, s: &ServidorMcp, t: &Tema, cx: &mut Context<Self>) -> gpui::Div {
        let livre = p.fazendo.is_none();
        let botao = |id: &'static str, rotulo: &'static str| botao_do_aviso(id, rotulo, t).when(!livre, |d| d.opacity(0.5));
        let nome = s.nome.clone();
        let ligado = s.estado != EstadoMcp::Desligado;
        let entrando = p.entrando.as_ref().filter(|(n, _)| *n == s.nome);
        let mut acoes = div().flex().flex_wrap().gap(px(6.)).pt(px(8.));
        if ligado && s.estado != EstadoMcp::Conectado {
            let n = nome.clone();
            match s.entrada {
                EntradaMcp::Navegador if s.estado == EstadoMcp::PrecisaEntrar => {
                    acoes = acoes.child(
                        botao("mcp-entrar", tr!("Entrar na conta"))
                            .on_click(cx.listener(move |this, _, _, cx| this.acao_mcp(tr!("Abrindo o navegador…"), Pergunta::McpEntrar { servidor: n.clone() }, cx))),
                    )
                }
                EntradaMcp::ClaudeAi => acoes = acoes.child(botao("mcp-claudeai", tr!("Conectar no claude.ai")).on_click(cx.listener(move |this, _, _, cx| this.abrir_conectores(n.clone(), cx)))),
                _ => {}
            }
        }
        if ligado {
            let n = nome.clone();
            acoes = acoes.child(
                botao("mcp-reconectar", if entrando.is_some() { tr!("Verificar a conexão") } else { tr!("Reconectar") })
                    .on_click(cx.listener(move |this, _, _, cx| this.acao_mcp(tr!("Conectando…"), Pergunta::McpReconectar { servidor: n.clone() }, cx))),
            );
        }
        if s.estado == EstadoMcp::Conectado && s.entrada == EntradaMcp::Navegador {
            let n = nome.clone();
            acoes = acoes.child(botao("mcp-sair", tr!("Sair da conta")).on_click(cx.listener(move |this, _, _, cx| this.acao_mcp(tr!("Saindo…"), Pergunta::McpSair { servidor: n.clone() }, cx))));
        }
        let n = nome.clone();
        acoes = acoes.child(botao("mcp-ligar", if ligado { tr!("Desligar") } else { tr!("Ligar") }).on_click(cx.listener(move |this, _, _, cx| {
            this.acao_mcp(if ligado { tr!("Desligando…") } else { tr!("Ligando…") }, Pergunta::McpLigar { servidor: n.clone(), ligado: !ligado }, cx)
        })));
        // só o que está num arquivo seu: o de um plugin, do claude.ai ou da organização sai por lá
        if matches!(s.escopo.as_str(), "local" | "user" | "project") {
            let (n, escopo) = (nome.clone(), s.escopo.clone());
            let certeza = p.expandida.is_some();
            acoes = acoes.child(botao("mcp-tirar", if certeza { tr!("Tirar mesmo?") } else { tr!("Tirar") }).text_color(t.erro).on_click(cx.listener(move |this, _, _, cx| {
                if certeza {
                    this.editar_no_painel(Edicao::McpTirar { nome: n.clone(), escopo: escopo.clone() }, cx);
                } else if let Some(p) = this.comando_aberto.as_mut() {
                    p.expandida = Some((0, 0));
                    cx.notify();
                }
            })));
        }
        let espera = entrando.map(|(_, url)| {
            let url = url.clone();
            let campo = p.campo.as_ref().map(|(c, _)| c.clone());
            div()
                .debug_selector(|| "mcp-entrando".into())
                .pt(px(8.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(div().text_color(t.st_esperando).child(tr!("Termine no navegador e clique em \"Verificar a conexão\".")))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.))
                        .child(botao("mcp-abrir-de-novo", tr!("Abrir a página de novo")).on_click(cx.listener(move |_, _, _, cx| crate::links_ui::abrir(&url, true, None, cx))))
                        .when(campo.is_none() && s.entrada == EntradaMcp::Navegador, |d| {
                            d.child(botao("mcp-colar", tr!("A página deu erro?")).on_click(cx.listener(|this, _, window, cx| this.abrir_campo_do_endereco(window, cx))))
                        }),
                )
                .children(campo.map(|campo| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(div().text_size(px(11.5)).text_color(t.apagado).child(tr!("Cole aqui o endereço que ficou na barra do navegador:")))
                        .child(div().flex().gap(px(6.)).child(div().flex_1().min_w_0().child(Input::new(&campo))).child(botao("mcp-mandar", tr!("Mandar")).on_click(cx.listener(|this, _, _, cx| this.mandar_endereco(cx)))))
                }))
        });
        let fatos: Vec<String> = [Some(np::escopo_em_palavras(&s.escopo)), s.versao.as_ref().map(|v| trf!("versão {v}", v)), s.onde.clone()].into_iter().flatten().filter(|x| !x.is_empty()).collect();
        div()
            .px(px(12.))
            .py(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_none().size(px(7.)).rounded_full().bg(cor_do_estado(s.estado, t)))
                    .child(div().flex_none().text_color(cor_do_estado(s.estado, t)).child(s.estado.rotulo()))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(11.5)).text_color(t.apagado).child(fatos.join(" · "))),
            )
            .children(s.erro.clone().filter(|_| s.estado == EstadoMcp::Falhou).map(|e| div().pt(px(6.)).text_color(t.erro).child(e)))
            .child(acoes)
            .children(espera)
            .when(!s.ferramentas.is_empty(), |d| {
                d.child(div().pt(px(10.)).pb(px(2.)).text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(t.apagado).child(trn!(s.ferramentas.len(), "{n} ferramenta", "{n} ferramentas"))).children(s.ferramentas.iter().map(|(nome, oque)| {
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(10.))
                        .py(px(2.))
                        .child(div().flex_none().max_w(gpui::relative(0.5)).truncate().text_color(t.texto).child(nome.clone()))
                        .child(div().flex_1().min_w_0().truncate().text_size(px(11.5)).text_color(t.apagado).children(oque.clone()))
                }))
            })
    }
}

fn cor_do_estado(e: EstadoMcp, t: &Tema) -> Hsla {
    match e {
        EstadoMcp::Conectado => t.st_trabalhando,
        EstadoMcp::Conectando | EstadoMcp::PrecisaEntrar => t.st_esperando,
        EstadoMcp::Falhou => t.erro,
        EstadoMcp::Desligado => t.apagado,
    }
}

#[cfg(test)]
impl Conversa {
    pub(super) fn painel_de_teste(&self) -> Option<(Painel, bool, Option<String>)> {
        self.comando_aberto.as_ref().map(|p| (p.qual, p.lendo || p.fazendo.is_some(), p.erro.clone()))
    }

    pub(super) fn campo_do_painel_de_teste(&self) -> Option<Entity<InputState>> {
        self.comando_aberto.as_ref()?.campo.as_ref().map(|(c, _)| c.clone())
    }
}
