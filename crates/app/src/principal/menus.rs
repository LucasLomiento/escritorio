//! Os menus da barra lateral (botão direito na sala, no agente e no projeto; port de `client/src/ui/sidebar.ts`), o
//! campo flutuante de renomear (sala ou conversa; `roomrename.ts`) e o de projeto (criar, editar, apagar e remover a
//! sala; `projetos.ts`).

use super::*;
use crate::menu::{ItemMenu, Menu};
use gpui::App;
use nucleo::tipos::{ProjectInfo, RoomInfo};

const NOME_SALA_MAX: usize = 40;
const TITULO_MAX: usize = 80;
const NOME_PROJETO_MAX: usize = 40;

pub(super) enum AlvoNome {
    Sala { caminho: String },
    Conversa(String),
    /// Um projeto vazio (`principal/vazios.rs`): renomear o que existe ou dar o nome a um novo.
    Vazio(String),
    NovoVazio,
}

pub(super) struct Renomear {
    alvo: AlvoNome,
    original: String,
    campo: Entity<InputState>,
    rotulo: &'static str,
    dica: String,
    erro: bool,
    x: f32,
    y: f32,
    _sub: Subscription,
}

#[derive(Clone)]
pub(super) enum ModoProjeto {
    Criar { sala: RoomInfo, agente: Option<String> },
    Editar { projeto: ProjectInfo },
    Apagar { projeto: ProjectInfo, conversas: usize },
    RemoverSala { sala: RoomInfo, parados: usize, projetos: usize },
}

pub(super) struct FormProjeto {
    modo: ModoProjeto,
    /// Remover projeto: a pasta vai junto para a lixeira (e o app esquece as abas e o texto não salvo dele).
    lixeira: bool,
    nome: Entity<InputState>,
    pasta: Entity<InputState>,
    nome_mexido: bool,
    erro: Option<String>,
    enviando: bool,
    x: f32,
    y: f32,
    _subs: Vec<Subscription>,
}

pub(super) enum Form {
    Renomear(Renomear),
    Projeto(FormProjeto),
}

/// A subpasta de um projeto escolhida no seletor de pastas: relativa à sala, com `/` (vazia é a sala inteira;
/// `None` se fica fora dela). Os dois lados canônicos, para o `\\?\` do Windows e os links não atrapalharem.
fn subpasta_de(sala: &std::path::Path, escolhida: &std::path::Path) -> Option<String> {
    let real = |p: &std::path::Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let rel = real(escolhida).strip_prefix(real(sala)).ok()?.to_path_buf();
    Some(rel.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect::<Vec<_>>().join("/"))
}

/// A pasta escolhida no seletor do sistema, como caminho de sala: sem o `\\?\` que o Windows às vezes põe na frente.
pub(super) fn pasta_escolhida(p: &std::path::Path) -> String {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\UNC\") {
        Some(resto) => format!(r"\\{resto}"),
        None => s.strip_prefix(r"\\?\").unwrap_or(&s).to_string(),
    }
}

/// Um caminho para comparar pastas: com "/", sem a barra do fim (e sem diferença de maiúsculas no Windows).
fn comparavel(p: &str) -> String {
    let s = p.trim().replace('\\', "/");
    let s = s.trim_end_matches('/').to_string();
    if cfg!(windows) { s.to_lowercase() } else { s }
}

/// `dentro` é `pasta` ou fica dentro dela.
fn contem(pasta: &str, dentro: &str) -> bool {
    let (p, d) = (comparavel(pasta), comparavel(dentro));
    !p.is_empty() && (d == p || d.starts_with(&format!("{p}/")))
}

/// A pasta do projeto pode ir para a lixeira? Não vai a que não existe mais, a raiz de um disco, uma que tem dentro a
/// pasta pessoal ou os dados do app (`protegidas`), nem uma com a pasta de outro projeto dentro (`outros`: nome e
/// pasta). O motivo, quando não.
fn motivo_sem_lixeira(pasta: &str, protegidas: &[String], outros: &[(String, String)]) -> Option<String> {
    let caminho = std::path::Path::new(pasta);
    if !caminho.is_absolute() || !caminho.is_dir() {
        return Some(tr!("A pasta não existe mais.").into());
    }
    if caminho.parent().is_none_or(|p| p.as_os_str().is_empty()) {
        return Some(tr!("A raiz de um disco não vai para a lixeira.").into());
    }
    if protegidas.iter().any(|p| !p.is_empty() && contem(pasta, p)) {
        return Some(tr!("A pasta tem dentro a sua pasta pessoal ou os dados do Bullpen: ela não vai para a lixeira por aqui.").into());
    }
    let dentro: Vec<&str> = outros.iter().filter(|(_, p)| contem(pasta, p) && comparavel(p) != comparavel(pasta)).map(|(n, _)| n.as_str()).collect();
    (!dentro.is_empty()).then(|| trf!("A pasta tem outros projetos dentro ({projetos}): remova-os antes.", projetos = dentro.join(", ")))
}

/// O nome de projeto sugerido pela subpasta: "web/app" -> "App".
fn nome_sugerido(pasta: &str) -> String {
    let base = nucleo::caminhos::basename(pasta).to_string();
    let mut cs = base.chars();
    cs.next().map(|c| c.to_uppercase().collect::<String>() + cs.as_str()).unwrap_or_default()
}

impl Principal {
    pub(super) fn agir(&self, f: impl FnOnce(&mut Principal, &mut Window, &mut Context<Principal>) + 'static) -> impl Fn(&mut Window, &mut App) + 'static {
        let fraca = self.eu.clone();
        let f = std::cell::RefCell::new(Some(f));
        move |w, cx| {
            if let Some(f) = f.borrow_mut().take() {
                let _ = fraca.update(cx, |p, cx| f(p, w, cx));
            }
        }
    }

    pub(super) fn abrir_menu(&mut self, x: f32, y: f32, itens: Vec<ItemMenu>, cx: &mut Context<Self>) {
        self.menu = (!itens.is_empty()).then(|| Menu::novo(x, y, itens));
        cx.notify();
    }

    /// Botão direito na sala (e o "⋯" do cabeçalho dela): Nova conversa, Nova sessão com cada IA pronta, Abrir na IDE,
    /// Abrir pasta, Abrir terminal na pasta, Git, Copiar caminho (`outras_ias_ui.rs`), Recolher, Renomear sala, Novo
    /// grupo…, Adicionar subpasta…, Fixar ou Desafixar, Mostrar dentro de … ou separado, os projetos vazios e Remover
    /// sala… (só sem agente vivo nela).
    pub(super) fn menu_da_sala(&mut self, sala_id: &str, x: f32, y: f32, cx: &mut Context<Self>) {
        let snap = self.escritorio.read(cx).snapshot.clone();
        let Some(sala) = snap.rooms.iter().find(|r| r.id == sala_id).cloned() else { return };
        let recolhida = self.recolhidas.contains(sala_id);
        let (id1, id2) = (sala.id.clone(), sala.id.clone());
        let (s1, s2) = (sala.clone(), sala.clone());
        let principais: Vec<&AgentInfo> = snap.agents.iter().filter(|a| a.room_id == sala.id && a.kind == AgentKind::Main).collect();
        let vivos = principais.iter().filter(|a| !a.guardado && a.status != AgentStatus::Offline).count();
        let parados = principais.len() - vivos;
        let n_proj = sala.projects.len();
        let (ax, ay) = (x, y);
        let fixar = if sala.pinned {
            let id = sala.id.clone();
            ItemMenu::novo(tr!("Desafixar projeto"), self.agir(move |p, _, cx| p.desafixar_sala(id, cx)))
        } else {
            let caminho = sala.path.clone();
            ItemMenu::novo(tr!("Fixar projeto"), self.agir(move |p, _, cx| p.fixar_pasta(caminho, false, cx)))
        };
        let id3 = sala.id.clone();
        // dentro da pasta de outro projeto: mostrar separado (ou de volta dentro dele)
        let casa = Self::casa(&snap);
        let mae = modelo::mae_pela_pasta(&snap, &sala.id, casa.as_deref()).and_then(|m| snap.rooms.iter().find(|r| r.id == m).cloned()).filter(|_| !self.separada_pelo_vazio(&snap, &sala.id));
        let separar = mae.map(|m| {
            let id = sala.id.clone();
            if self.soltas_pela_pasta(&snap).contains(&sala.id) {
                ItemMenu::novo(trf!("Mostrar dentro de {projeto}", projeto = m.name), self.agir(move |p, _, cx| p.separar_subprojeto(&id, false, cx)))
            } else {
                ItemMenu::novo(tr!("Mostrar como projeto separado"), self.agir(move |p, _, cx| p.separar_subprojeto(&id, true, cx)))
            }
        });
        // abrir sessão (o Claude Code ou uma IA pronta) e o que se faz com a pasta, antes dos itens do projeto
        let mut itens = self.itens_de_sessao(&sala.id);
        itens.push(ItemMenu::Sep);
        itens.extend(self.itens_da_pasta(&sala));
        itens.push(ItemMenu::Sep);
        itens.extend(vec![
            ItemMenu::novo(if recolhida { tr!("Mostrar os agentes") } else { tr!("Recolher o projeto") }, self.agir(move |p, _, cx| {
                p.alternar_sala(&id1);
                cx.notify();
            })),
            ItemMenu::novo(tr!("Renomear projeto"), self.agir(move |p, w, cx| p.abrir_renomear_sala(&id2, ax, ay, w, cx))),
            ItemMenu::novo(tr!("Novo grupo…"), self.agir(move |p, w, cx| p.abrir_projeto(ModoProjeto::Criar { sala: s1, agente: None }, ax, ay, w, cx))),
            ItemMenu::novo(tr!("Adicionar subpasta…"), self.agir(move |p, w, cx| p.adicionar_subpasta(&id3, w, cx))),
            fixar,
        ]);
        itens.extend(separar);
        // os projetos vazios: Mover para …, Tirar do projeto vazio
        itens.extend(self.itens_vazio_da_sala(&sala.id));
        itens.extend([
            ItemMenu::Sep,
            ItemMenu::novo(tr!("Remover projeto…"), self.agir(move |p, w, cx| p.abrir_projeto(ModoProjeto::RemoverSala { sala: s2, parados, projetos: n_proj }, ax, ay, w, cx)))
                .desativado(vivos > 0)
                .dica((vivos > 0).then(|| trn!(vivos, "{n} agente vivo nele: encerre ou demita antes de remover.", "{n} agentes vivos nele: encerre ou demita antes de remover."))),
        ]);
        self.abrir_menu(x, y, itens, cx);
    }

    /// Botão direito num agente principal: Renomear…, Bifurcar conversa, Abrir em outra janela e os projetos da sala.
    pub(super) fn menu_do_agente(&mut self, agente_id: &str, x: f32, y: f32, cx: &mut Context<Self>) {
        let snap = self.escritorio.read(cx).snapshot.clone();
        let Some(a) = snap.agents.iter().find(|a| a.id == agente_id).cloned() else { return };
        let Some(sala) = snap.rooms.iter().find(|r| r.id == a.room_id).cloned() else { return };
        if a.kind != AgentKind::Main {
            return;
        }
        let claude = a.do_claude() && !a.id.starts_with("demo:");
        let mut itens = Vec::new();
        let (ax, ay) = (x, y);
        let id = a.id.clone();
        itens.push(ItemMenu::novo(tr!("Renomear…"), self.agir(move |p, w, cx| p.abrir_renomear_conversa(&id, ax, ay, w, cx))));
        if claude {
            let id = a.id.clone();
            itens.push(ItemMenu::novo(tr!("Bifurcar conversa"), self.agir(move |p, _, cx| p.bifurcar(id, cx))));
        }
        let id = a.id.clone();
        itens.push(ItemMenu::novo(tr!("Abrir em outra janela"), self.agir(move |p, _, cx| p.abrir_outra_janela(id, cx))));
        itens.push(ItemMenu::Sep);
        for pr in &self.projetos_em_ordem(&sala) {
            let atual = a.project.as_deref() == Some(pr.id.as_str());
            let (id, pid) = (a.id.clone(), pr.id.clone());
            itens.push(ItemMenu::novo(if atual { format!("✓ {}", pr.name) } else { pr.name.clone() }, self.agir(move |p, _, cx| p.mover_para_projeto(id, Some(pid), cx))).desativado(atual));
        }
        if !sala.projects.is_empty() {
            let id = a.id.clone();
            let sem = a.project.is_none();
            itens.push(ItemMenu::novo(if sem { trf!("✓ {nome}", nome = tr!("Sem grupo")) } else { tr!("Sem grupo").to_string() }, self.agir(move |p, _, cx| p.mover_para_projeto(id, None, cx))).desativado(sem));
            itens.push(ItemMenu::Sep);
        }
        let id = a.id.clone();
        itens.push(ItemMenu::novo(tr!("Novo grupo com esta conversa…"), self.agir(move |p, w, cx| p.abrir_projeto(ModoProjeto::Criar { sala, agente: Some(id) }, ax, ay, w, cx))));
        // outro projeto (também arrastando a conversa até ele): a pasta não muda
        if snap.rooms.len() > 1 || a.cwd.as_deref().is_some_and(|c| nucleo::modelo::salas::normalize_cwd(c) != a.room_id) {
            let id = a.id.clone();
            // o menu atual fecha depois do clique (adiado): o dos projetos abre depois disso
            itens.push(
                ItemMenu::novo(
                    tr!("Mover para outro projeto…"),
                    self.agir(move |p, _, cx| {
                        let eu = p.eu.clone();
                        cx.defer(move |cx| {
                            let _ = eu.update(cx, |p, cx| p.menu_mover_para_sala(&id, ax, ay, cx));
                        });
                    }),
                )
                .atalho(crate::atalhos::rotulo(cx, crate::atalhos::Acao::MoverAgente)),
            );
        }
        self.abrir_menu(x, y, itens, cx);
    }

    /// O "⋯" (ou botão direito) de um projeto: Nova sessão no projeto, Renomear ou mudar a subpasta…, Novo projeto…,
    /// Apagar projeto….
    pub(super) fn menu_do_projeto(&mut self, sala_id: &str, projeto_id: &str, conversas: usize, x: f32, y: f32, cx: &mut Context<Self>) {
        let snap = self.escritorio.read(cx).snapshot.clone();
        let Some(sala) = snap.rooms.iter().find(|r| r.id == sala_id).cloned() else { return };
        let Some(projeto) = sala.projects.iter().find(|p| p.id == projeto_id).cloned() else { return };
        let (ax, ay) = (x, y);
        let (s1, s3) = (sala.id.clone(), sala.clone());
        let (p1, p2, p3) = (projeto.id.clone(), projeto.clone(), projeto.clone());
        let itens = vec![
            ItemMenu::novo(tr!("Nova sessão no grupo"), self.agir(move |p, _, cx| p.nova_sessao_no_projeto(s1, Some(p1), cx))),
            ItemMenu::Sep,
            ItemMenu::novo(tr!("Renomear ou mudar a subpasta…"), self.agir(move |p, w, cx| p.abrir_projeto(ModoProjeto::Editar { projeto: p2 }, ax, ay, w, cx))),
            ItemMenu::novo(tr!("Novo grupo…"), self.agir(move |p, w, cx| p.abrir_projeto(ModoProjeto::Criar { sala: s3, agente: None }, ax, ay, w, cx))),
            ItemMenu::Sep,
            ItemMenu::novo(tr!("Apagar grupo…"), self.agir(move |p, w, cx| p.abrir_projeto(ModoProjeto::Apagar { projeto: p3, conversas }, ax, ay, w, cx))),
        ];
        self.abrir_menu(x, y, itens, cx);
    }

    /// Botão direito no espaço vazio da barra lateral (e o "+" ao lado da busca): Adicionar projeto…, Adicionar projeto
    /// vazio…, Clonar repositório… (`principal/clonar.rs`).
    pub(super) fn menu_da_lateral(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let itens = vec![
            ItemMenu::novo(tr!("Adicionar projeto…"), self.agir(|p, w, cx| p.adicionar_sala(w, cx))),
            ItemMenu::novo(tr!("Adicionar projeto vazio…"), self.agir(move |p, w, cx| p.abrir_novo_vazio(x, y, w, cx))),
            ItemMenu::novo(tr!("Clonar repositório…"), self.agir(|p, w, cx| p.abrir_clonar(None, w, cx))),
        ];
        self.abrir_menu(x, y, itens, cx);
    }

    // ------------------------------------------------------------ ações

    /// "Adicionar projeto…": o seletor de pastas do sistema (o mesmo do Novo agente); a pasta escolhida vira sala fixa e
    /// abre. Cancelar não muda nada.
    pub(super) fn adicionar_sala(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let escolha = cx.prompt_for_paths(gpui::PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(tr!("Adicionar").into()) });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(pastas))) = escolha.await else { return };
            let Some(pasta) = pastas.into_iter().next() else { return };
            let _ = this.update(cx, |p: &mut Principal, cx| p.fixar_pasta(pasta_escolhida(&pasta), true, cx));
        })
        .detach();
    }

    /// "Adicionar subpasta…": o seletor de pastas abre dentro da pasta do projeto; a escolhida (que tem que ficar dentro
    /// dela) vira projeto fixo e aparece dentro dele, como subprojeto (ele abre, se estava recolhido). Cancelar não muda
    /// nada.
    pub(super) fn adicionar_subpasta(&mut self, sala_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let Some(sala) = self.escritorio.read(cx).snapshot.rooms.iter().find(|r| r.id == sala_id).cloned() else { return };
        let escolha = crate::seletor_pasta::escolher_pasta_em(std::path::Path::new(&sala.path), tr!("Adicionar").into(), window, cx);
        cx.spawn(async move |this, cx| {
            let Some(pasta) = escolha.await else { return };
            let _ = this.update(cx, |p: &mut Principal, cx| {
                let pasta = pasta_escolhida(&pasta);
                let id = nucleo::modelo::salas::normalize_cwd(&pasta);
                if !nucleo::modelo::salas::pasta_dentro_de(&sala.path, &id) {
                    p.avisar(trf!("Não deu: a pasta tem que ficar dentro do projeto {sala}", sala = sala.name), cx);
                    return;
                }
                // a mãe (e as de cima dela) abre para o subprojeto novo aparecer; separado antes, volta para dentro
                p.recolhidas.remove(&sala.id);
                let snap = p.escritorio.read(cx).snapshot.clone();
                p.abrir_caminho_da_sala(&snap, &sala.id);
                p.soltas.remove(&id);
                // escolhida como subpasta: fica dentro mesmo fora de um repositório git
                p.dentro.insert(id);
                p.gravar_interface();
                p.fixar_pasta(pasta, true, cx);
            });
        })
        .detach();
    }

    /// "Mostrar como projeto separado" (`separar`) num subprojeto: ele vai para o primeiro nível da barra lateral; "Mostrar
    /// dentro de …" o põe dentro da sala de cima (e as salas-mães abrem), mesmo fora de um repositório git. Fica no
    /// `interface.json` (`salasSoltas` e `salasDentro`).
    pub(super) fn separar_subprojeto(&mut self, sala_id: &str, separar: bool, cx: &mut Context<Self>) {
        if separar {
            self.soltas.insert(sala_id.to_string());
            self.dentro.remove(sala_id);
        } else {
            self.soltas.remove(sala_id);
            self.dentro.insert(sala_id.to_string());
            let snap = self.escritorio.read(cx).snapshot.clone();
            self.abrir_caminho_da_sala(&snap, sala_id);
        }
        self.gravar_interface();
        cx.notify();
    }

    /// A parte depois da escolha (Adicionar projeto…, Fixar projeto): a pasta vai para as salas fixas, com a conta padrão
    /// (como no Novo agente), e a sala aparece na hora; `abrir` mostra a IDE e o painel dela.
    pub(super) fn fixar_pasta(&mut self, pasta: String, abrir: bool, cx: &mut Context<Self>) {
        // nos testes não há núcleo: fica anotado o que iria para ele
        #[cfg(test)]
        self.fixadas_no_teste.push(pasta.clone());
        let t = self.escritorio.read(cx).com_nucleo(cx, move |e| e.fixar_sala(&pasta, None).map(|id| (id, e.snapshot().clone())));
        cx.spawn(async move |this, cx| {
            let r = t.await.unwrap_or(Err(tr!("o Office não respondeu").into()));
            let _ = this.update(cx, |p: &mut Principal, cx| {
                match r {
                    Ok((id, snap)) => {
                        p.escritorio.update(cx, |e, cx| {
                            e.snapshot = snap;
                            cx.notify();
                        });
                        if abrir {
                            p.abrir_sala(&id, cx);
                        }
                    }
                    Err(e) => p.avisar(trf!("Não deu: {erro}", erro = e), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Desafixar projeto: a sala sai das fixas (nada é apagado) e some da barra lateral se não tiver sessões.
    pub(super) fn desafixar_sala(&mut self, sala_id: String, cx: &mut Context<Self>) {
        let t = self.escritorio.read(cx).com_nucleo(cx, move |e| {
            e.desafixar_sala(&sala_id);
            e.snapshot().clone()
        });
        cx.spawn(async move |this, cx| {
            let Some(snap) = t.await else { return };
            let _ = this.update(cx, |p: &mut Principal, cx| {
                p.escritorio.update(cx, |e, cx| {
                    e.snapshot = snap;
                    cx.notify();
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Bifurcar: conversa nova com o contexto desta (no mesmo projeto da original), mostrada na janela da conversa.
    pub(super) fn bifurcar(&mut self, agente_id: String, cx: &mut Context<Self>) {
        let (s, projeto) = {
            let e = self.escritorio.read(cx);
            (e.sessoes(), e.snapshot.agents.iter().find(|a| a.id == agente_id).and_then(|a| a.project.clone()))
        };
        let Some(s) = s else { return };
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { s.bifurcar(&agente_id, sessoes::Abrir::default()) }).await;
            let _ = this.update(cx, |p: &mut Principal, cx| match r {
                Ok(pty) => {
                    if let Some(pr) = projeto {
                        let novo = pty.agent_id.clone();
                        p.escritorio.read(cx).no_nucleo(move |n| {
                            let _ = n.atribuir_projeto(&novo, Some(&pr));
                        });
                    }
                    p.selecionado = Some(pty.agent_id.clone());
                    p.abrir_conversa(cx);
                    cx.notify();
                }
                Err(e) => p.avisar(trf!("Não deu: {erro}", erro = e.mensagem), cx),
            });
        })
        .detach();
    }

    /// Põe a conversa no projeto (None: "Sem grupo").
    pub(super) fn mover_para_projeto(&mut self, agente_id: String, projeto: Option<String>, cx: &mut Context<Self>) {
        let t = self.escritorio.read(cx).com_nucleo(cx, move |n| n.atribuir_projeto(&agente_id, projeto.as_deref()));
        cx.spawn(async move |this, cx| {
            if let Some(Err(e)) = t.await {
                let _ = this.update(cx, |p: &mut Principal, cx| p.avisar(trf!("Não deu: {erro}", erro = e), cx));
            }
        })
        .detach();
    }

    /// Leva a conversa para outra sala (e, se vier, para um projeto de lá). A pasta dela não muda: ela continua rodando
    /// e é retomada onde começou. A sala (e o projeto) de destino abre para mostrar a conversa chegando.
    pub(super) fn mover_para_sala(&mut self, agente_id: String, sala: String, projeto: Option<String>, cx: &mut Context<Self>) {
        self.recolhidas.remove(&sala);
        if let Some(p) = &projeto {
            self.secoes_fechadas.remove(&format!("{sala}\n{p}"));
        }
        self.gravar_interface();
        let t = self.escritorio.read(cx).com_nucleo(cx, move |n| n.mover_para_sala(&agente_id, &sala, projeto.as_deref()));
        cx.spawn(async move |this, cx| {
            if let Some(Err(e)) = t.await {
                let _ = this.update(cx, |p: &mut Principal, cx| p.avisar(trf!("Não deu: {erro}", erro = e), cx));
            }
        })
        .detach();
        cx.notify();
    }

    /// "Mover para outro projeto…": os outros projetos (salas), no mesmo lugar do menu (e o da pasta da conversa, se ela
    /// saiu de lá).
    pub(super) fn menu_mover_para_sala(&mut self, agente_id: &str, x: f32, y: f32, cx: &mut Context<Self>) {
        let snap = self.escritorio.read(cx).snapshot.clone();
        let Some(a) = snap.agents.iter().find(|a| a.id == agente_id).cloned() else { return };
        let casa = a.cwd.as_deref().map(nucleo::modelo::salas::normalize_cwd);
        let mut itens = Vec::new();
        for id in self.salas_em_ordem(&snap) {
            let Some(r) = snap.rooms.iter().find(|r| r.id == id) else { continue };
            let atual = r.id == a.room_id;
            let (aid, sid) = (a.id.clone(), r.id.clone());
            let rotulo = if atual { format!("✓ {}", r.name) } else { r.name.clone() };
            itens.push(ItemMenu::novo(rotulo, self.agir(move |p, _, cx| p.mover_para_sala(aid, sid, None, cx))).desativado(atual));
        }
        // o projeto da pasta saiu do escritório (ficou vazio): dá para voltar mesmo assim
        if let Some(casa) = casa.filter(|c| *c != a.room_id && !snap.rooms.iter().any(|r| r.id == *c)) {
            let nome = casa.rsplit(['/', '\\']).find(|s| !s.is_empty()).unwrap_or(&casa).to_string();
            let aid = a.id.clone();
            itens.push(ItemMenu::Sep);
            itens.push(ItemMenu::novo(trf!("Voltar para {nome}", nome), self.agir(move |p, _, cx| p.mover_para_sala(aid, casa.clone(), None, cx))));
        }
        self.abrir_menu(x, y, itens, cx);
    }

    /// "+" do projeto: o Claude Code num terminal, na pasta da sala, já dentro do projeto.
    pub(super) fn nova_sessao_no_projeto(&mut self, sala_id: String, projeto_id: Option<String>, cx: &mut Context<Self>) {
        let (snap, s) = {
            let e = self.escritorio.read(cx);
            (e.snapshot.clone(), e.sessoes())
        };
        let (Some(s), Some(sala)) = (s, snap.rooms.iter().find(|r| r.id == sala_id).cloned()) else { return };
        // a sala recolhida e a seção fechada abrem para mostrar a conversa nova
        self.recolhidas.remove(&sala.id);
        if let Some(projeto_id) = &projeto_id {
            self.secoes_fechadas.remove(&format!("{}\n{}", sala.id, projeto_id));
        }
        self.gravar_interface();
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { s.criar_terminal(sessoes::NovaSessao { cwd: sala.path.clone(), conta: sala.account.clone(), ..Default::default() }) }).await;
            let _ = this.update(cx, |p: &mut Principal, cx| match r {
                Ok(pty) => {
                    if let Some(projeto_id) = projeto_id {
                        let novo = pty.agent_id.clone();
                        p.escritorio.read(cx).no_nucleo(move |n| {
                            let _ = n.atribuir_projeto(&novo, Some(&projeto_id));
                        });
                    }
                    p.selecionado = Some(pty.agent_id.clone());
                    p.abrir_conversa(cx);
                    cx.notify();
                }
                Err(e) => p.avisar(trf!("Não deu: {erro}", erro = e.mensagem), cx),
            });
        })
        .detach();
    }

    // ------------------------------------------------------------ renomear

    pub(super) fn abrir_renomear_sala(&mut self, sala_id: &str, x: f32, y: f32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sala) = self.escritorio.read(cx).snapshot.rooms.iter().find(|r| r.id == sala_id).cloned() else { return };
        let pasta = sala.path.split(['/', '\\']).rfind(|s| !s.is_empty()).unwrap_or(&sala.path).to_string();
        let dica = trf!("Enter salva · Esc cancela · vazio volta a “{pasta}”", pasta);
        self.abrir_renomear(AlvoNome::Sala { caminho: sala.path.clone() }, sala.name.clone(), sala.name.clone(), tm!("Renomear projeto"), dica, x, y, window, cx);
    }

    pub(super) fn abrir_renomear_conversa(&mut self, agente_id: &str, x: f32, y: f32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(a) = self.escritorio.read(cx).snapshot.agents.iter().find(|a| a.id == agente_id).cloned() else { return };
        if a.kind != AgentKind::Main {
            return;
        }
        let original = if a.nome_proprio { a.name.clone() } else { String::new() };
        let dica = if a.nome_proprio { tr!("Enter salva · Esc cancela · vazio volta ao título do Claude") } else { tr!("Enter salva · Esc cancela") };
        self.abrir_renomear(AlvoNome::Conversa(a.id.clone()), original, a.name.clone(), tm!("Renomear conversa"), dica.into(), x, y, window, cx);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn abrir_renomear(&mut self, alvo: AlvoNome, original: String, valor: String, rotulo: &'static str, dica: String, x: f32, y: f32, window: &mut Window, cx: &mut Context<Self>) {
        let max = if matches!(alvo, AlvoNome::Sala { .. }) { NOME_SALA_MAX } else { TITULO_MAX };
        let campo = cx.new(|cx| {
            let mut c = InputState::new(window, cx).default_value(valor);
            c.focus(window, cx);
            c.select_all(window, cx);
            let _ = max;
            c
        });
        let sub = cx.subscribe_in(&campo, window, |this: &mut Principal, _, ev: &InputEvent, _, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.confirmar_form(cx);
            }
        });
        self.menu = None;
        self.form = Some(Form::Renomear(Renomear { alvo, original, campo, rotulo, dica, erro: false, x, y, _sub: sub }));
        cx.notify();
    }

    // ------------------------------------------------------------ projeto

    pub(super) fn abrir_projeto(&mut self, modo: ModoProjeto, x: f32, y: f32, window: &mut Window, cx: &mut Context<Self>) {
        let (nome0, pasta0) = match &modo {
            ModoProjeto::Editar { projeto, .. } => (projeto.name.clone(), projeto.folder.clone().unwrap_or_default()),
            _ => (String::new(), String::new()),
        };
        let apagar = matches!(modo, ModoProjeto::Apagar { .. } | ModoProjeto::RemoverSala { .. });
        let nome = cx.new(|cx| {
            let mut c = InputState::new(window, cx).placeholder(tr!("Nome do grupo")).default_value(nome0);
            if !apagar {
                c.focus(window, cx);
                c.select_all(window, cx);
            }
            c
        });
        let pasta = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Subpasta (opcional), ex.: oasis/")).default_value(pasta0));
        let mut subs = vec![
            cx.subscribe_in(&nome, window, |this: &mut Principal, _, ev: &InputEvent, _, cx| match ev {
                InputEvent::PressEnter { .. } => this.confirmar_form(cx),
                InputEvent::Change => {
                    if let Some(Form::Projeto(f)) = &mut this.form {
                        f.nome_mexido = true;
                    }
                }
                _ => {}
            }),
            // escolheu a pasta antes do nome: o nome sugerido é o da pasta
            cx.subscribe_in(&pasta, window, |this: &mut Principal, campo, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { .. } => this.confirmar_form(cx),
                InputEvent::Change => {
                    let v = campo.read(cx).value().trim().to_string();
                    let Some(Form::Projeto(f)) = &mut this.form else { return };
                    if f.nome_mexido || !matches!(f.modo, ModoProjeto::Criar { .. }) {
                        return;
                    }
                    let sugerido = nome_sugerido(&v);
                    let nome = f.nome.clone();
                    nome.update(cx, |n, cx| n.set_value(sugerido, window, cx));
                    // o set_value dispara Change: continua "não mexido"
                    if let Some(Form::Projeto(f)) = &mut this.form {
                        f.nome_mexido = false;
                    }
                }
                _ => {}
            }),
        ];
        subs.shrink_to_fit();
        self.menu = None;
        self.form = Some(Form::Projeto(FormProjeto { modo, lixeira: false, nome, pasta, nome_mexido: false, erro: None, enviando: false, x, y, _subs: subs }));
        cx.notify();
    }

    /// "Procurar…" ao lado da subpasta: o seletor de pastas do sistema; a escolhida (dentro da sala) vai para o campo.
    pub(super) fn procurar_subpasta(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::Projeto(f)) = &self.form else { return };
        let sala = match &f.modo {
            ModoProjeto::Criar { sala, .. } => Some(sala.clone()),
            ModoProjeto::Editar { projeto } => self.escritorio.read(cx).snapshot.rooms.iter().find(|r| r.projects.iter().any(|p| p.id == projeto.id)).cloned(),
            _ => None,
        };
        let Some(sala) = sala else { return };
        let escolha = cx.prompt_for_paths(gpui::PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(tr!("Escolher").into()) });
        cx.spawn_in(window, async move |this, cx| {
            // cancelar o diálogo não muda nada
            let Ok(Ok(Some(pastas))) = escolha.await else { return };
            let Some(pasta) = pastas.into_iter().next() else { return };
            let _ = this.update_in(cx, |p: &mut Principal, window, cx| {
                let Some(Form::Projeto(f)) = &mut p.form else { return };
                match subpasta_de(std::path::Path::new(&sala.path), &pasta) {
                    Some(rel) => {
                        f.erro = None;
                        // o set_value não dispara Change: o nome sugerido vai daqui, como quando se digita a subpasta
                        if !f.nome_mexido && matches!(f.modo, ModoProjeto::Criar { .. }) && !rel.is_empty() {
                            let sugerido = nome_sugerido(&rel);
                            f.nome.update(cx, |n, cx| n.set_value(sugerido, window, cx));
                        }
                        f.pasta.update(cx, |c, cx| c.set_value(rel, window, cx));
                    }
                    None => f.erro = Some(trf!("Não deu: a pasta tem que ficar dentro do projeto {sala}", sala = sala.name)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Enter (ou o botão): grava o nome, cria/edita/apaga o projeto ou remove a sala.
    pub(super) fn confirmar_form(&mut self, cx: &mut Context<Self>) {
        match &mut self.form {
            Some(Form::Renomear(r)) => {
                let valor: String = r.campo.read(cx).value().split_whitespace().collect::<Vec<_>>().join(" ");
                // o projeto vazio: o nome fica no arquivo dele, sem passar pelo escritório
                let vazio = match &r.alvo {
                    AlvoNome::Vazio(id) => Some(Some(id.clone())),
                    AlvoNome::NovoVazio => Some(None),
                    _ => None,
                };
                if let Some(v) = vazio {
                    match self.confirmar_nome_vazio(v, &valor, cx) {
                        Ok(()) => self.form = None,
                        Err(e) => {
                            if let Some(Form::Renomear(f)) = &mut self.form {
                                f.dica = e;
                                f.erro = true;
                            }
                        }
                    }
                    cx.notify();
                    return;
                }
                let (max, nome) = match &r.alvo {
                    AlvoNome::Sala { .. } | AlvoNome::Vazio(_) | AlvoNome::NovoVazio => (NOME_SALA_MAX, valor.chars().take(NOME_SALA_MAX).collect::<String>()),
                    AlvoNome::Conversa(_) => (TITULO_MAX, valor.chars().take(TITULO_MAX).collect::<String>()),
                };
                let _ = max;
                let atual = match &r.alvo {
                    AlvoNome::Conversa(id) => self.escritorio.read(cx).snapshot.agents.iter().find(|a| a.id == *id).map(|a| a.name.clone()).unwrap_or_default(),
                    AlvoNome::Sala { .. } | AlvoNome::Vazio(_) | AlvoNome::NovoVazio => r.original.clone(),
                };
                // sem mudança (ou o mesmo título automático): só fecha
                if nome == r.original || (r.original.is_empty() && nome == atual) {
                    self.form = None;
                    cx.notify();
                    return;
                }
                let t = match &r.alvo {
                    AlvoNome::Sala { caminho, .. } => {
                        let (c, n) = (caminho.clone(), nome.clone());
                        self.escritorio.read(cx).com_nucleo(cx, move |e| {
                            e.renomear_sala(&c, &n);
                            Ok(())
                        })
                    }
                    AlvoNome::Conversa(id) => {
                        let (id, n) = (id.clone(), nome.clone());
                        // o nome novo vai também ao Remote Control das conversas nativas dele (o rename_session)
                        let sessoes = self.escritorio.read(cx).sessoes();
                        self.escritorio.read(cx).com_nucleo(cx, move |e| {
                            let r = e.renomear(&id, &n);
                            if r.is_ok()
                                && let Some(s) = sessoes
                            {
                                s.renomear_remoto(&id, &n);
                            }
                            r
                        })
                    }
                    AlvoNome::Vazio(_) | AlvoNome::NovoVazio => return,
                };
                cx.spawn(async move |this, cx| {
                    let r = t.await.unwrap_or(Err(tr!("o Office não respondeu").into()));
                    let _ = this.update(cx, |p: &mut Principal, cx| {
                        match r {
                            Ok(()) => p.form = None,
                            Err(e) => {
                                if let Some(Form::Renomear(f)) = &mut p.form {
                                    f.dica = trf!("Não deu: {erro}", erro = e);
                                    f.erro = true;
                                }
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            Some(Form::Projeto(f)) => {
                if f.enviando {
                    return;
                }
                let nome: String = f.nome.read(cx).value().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(NOME_PROJETO_MAX).collect();
                let pasta = f.pasta.read(cx).value().trim().trim_matches('/').to_string();
                let modo = f.modo.clone();
                if matches!(modo, ModoProjeto::Criar { .. } | ModoProjeto::Editar { .. }) && nome.is_empty() {
                    f.erro = Some(tr!("Não deu: o grupo precisa de um nome").into());
                    cx.notify();
                    return;
                }
                if let ModoProjeto::RemoverSala { sala, .. } = &modo
                    && f.lixeira
                {
                    let sala = sala.clone();
                    self.remover_com_a_pasta(sala, cx);
                    return;
                }
                f.enviando = true;
                let t = self.escritorio.read(cx).com_nucleo(cx, move |e| -> Result<(), String> {
                    match modo {
                        ModoProjeto::Criar { sala, agente } => {
                            let p = e.criar_projeto(&sala.id, &nome, (!pasta.is_empty()).then_some(pasta.as_str()))?;
                            if let Some(a) = agente {
                                e.atribuir_projeto(&a, Some(&p.id))?;
                            }
                            Ok(())
                        }
                        ModoProjeto::Editar { projeto, .. } => e.editar_projeto(&projeto.id, Some(&nome), Some(&pasta)).map(|_| ()),
                        ModoProjeto::Apagar { projeto, .. } => e.apagar_projeto(&projeto.id),
                        ModoProjeto::RemoverSala { sala, .. } => e.remover_sala(&sala.id).map_err(|r| match r {
                            nucleo::modelo::office::RemoverSala::NaoExiste => tr!("o projeto não existe mais").to_string(),
                            nucleo::modelo::office::RemoverSala::TemAgentes => tr!("ainda há agentes vivos nela").to_string(),
                        }),
                    }
                });
                cx.spawn(async move |this, cx| {
                    let r = t.await.unwrap_or(Err(tr!("o Office não respondeu").into()));
                    let _ = this.update(cx, |p: &mut Principal, cx| {
                        match r {
                            Ok(()) => p.form = None,
                            Err(e) => {
                                if let Some(Form::Projeto(f)) = &mut p.form {
                                    f.erro = Some(trf!("Não deu: {erro}", erro = e));
                                    f.enviando = false;
                                }
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            None => {}
        }
    }

    /// Clique fora: o renomear salva; o de projeto cancela.
    pub(super) fn clique_fora_do_form(&mut self, cx: &mut Context<Self>) {
        match &self.form {
            Some(Form::Renomear(_)) => self.confirmar_form(cx),
            Some(Form::Projeto(_)) => self.form = None,
            None => {}
        }
        cx.notify();
    }

    /// Por que a pasta deste projeto não pode ir para a lixeira (nada: pode).
    fn motivo_da_lixeira(&self, sala: &RoomInfo, cx: &App) -> Option<String> {
        let snap = &self.escritorio.read(cx).snapshot;
        let casa = Self::casa(snap).unwrap_or_else(nucleo::caminhos::casa);
        let protegidas = [casa, nucleo::Config::padrao().dados.to_string_lossy().to_string()];
        let outros: Vec<(String, String)> = snap.rooms.iter().filter(|r| r.id != sala.id).map(|r| (r.name.clone(), r.path.clone())).collect();
        motivo_sem_lixeira(&sala.path, &protegidas, &outros)
    }

    /// A caixa "Mover também a pasta para a Lixeira" do Remover projeto.
    pub(super) fn alternar_lixeira(&mut self, cx: &mut Context<Self>) {
        let Some(Form::Projeto(f)) = &self.form else { return };
        let ModoProjeto::RemoverSala { sala, .. } = &f.modo else { return };
        let pode = self.motivo_da_lixeira(sala, cx).is_none();
        if let Some(Form::Projeto(f)) = &mut self.form
            && !f.enviando
        {
            f.lixeira = pode && !f.lixeira;
            f.erro = None;
        }
        cx.notify();
    }

    /// Remover projeto com a pasta (como o "Also move this repository to the Recycle Bin" do GitHub Desktop): a IDE dele
    /// fecha, a pasta vai para a lixeira (em fundo, com novas tentativas por alguns segundos) e só então o projeto sai
    /// da lista e o app esquece o que guardava dele (as abas, o texto não salvo, o lugar nos projetos vazios, recolhido
    /// ou separado). Se a pasta não vai, nada muda e a caixa mostra o porquê. As conversas continuam no histórico do
    /// Claude Code (o `~/.claude` só é lido).
    fn remover_com_a_pasta(&mut self, sala: RoomInfo, cx: &mut Context<Self>) {
        let motivo = self.motivo_da_lixeira(&sala, cx);
        let Some(Form::Projeto(f)) = &mut self.form else { return };
        if let Some(m) = motivo {
            f.erro = Some(m);
            f.lixeira = false;
            cx.notify();
            return;
        }
        f.enviando = true;
        f.erro = None;
        // a IDE do projeto olha a pasta (e grava as abas dela): fecha antes
        if self.ide.as_ref().is_some_and(|(id, _)| *id == sala.id) {
            self.ide = None;
        }
        if self.gaveta_sala.as_deref() == Some(sala.id.as_str()) {
            self.gaveta_sala = None;
        }
        let pasta = std::path::PathBuf::from(&sala.path);
        let tarefa = cx.background_executor().spawn(async move { crate::ide::escrita::pasta_para_lixeira(&pasta) });
        cx.spawn(async move |this, cx| {
            let r = tarefa.await;
            let _ = this.update(cx, |p: &mut Principal, cx| {
                match r {
                    Ok(()) => p.depois_da_pasta_na_lixeira(sala, cx),
                    Err(e) => {
                        if let Some(Form::Projeto(f)) = &mut p.form {
                            f.erro = Some(trf!("Não deu para mover a pasta para a Lixeira: {erro}. Feche o que estiver usando a pasta (um terminal aberto nela, por exemplo) e tente de novo.", erro = e));
                            f.enviando = false;
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A pasta foi para a lixeira: o app esquece o projeto e ele sai da lista.
    fn depois_da_pasta_na_lixeira(&mut self, sala: RoomInfo, cx: &mut Context<Self>) {
        crate::ide::esquecer_projeto(std::path::Path::new(&sala.path));
        if crate::vazios::mover_sala(&mut self.vazios, &sala.id, None) {
            self.gravar_vazios(cx);
        }
        self.recolhidas.remove(&sala.id);
        self.soltas.remove(&sala.id);
        self.gravar_interface();
        #[cfg(test)]
        self.lixeira_no_teste.push(sala.path.clone());
        let id = sala.id.clone();
        // como no Remover sem a pasta: o snapshot novo chega na próxima revisão do escritório
        let t = self.escritorio.read(cx).com_nucleo(cx, move |e| e.remover_sala(&id).is_ok());
        cx.spawn(async move |this, cx| {
            if t.await == Some(false) {
                log::warn!("Remover projeto: a pasta foi para a lixeira, mas o projeto não saiu da lista");
            }
            let _ = this.update(cx, |p: &mut Principal, cx| {
                p.form = None;
                cx.notify();
            });
        })
        .detach();
    }

    // ------------------------------------------------------------ desenho

    pub(super) fn render_menu(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let m = self.menu.as_ref()?;
        let t = Tema::global(cx).clone();
        let v = window.viewport_size();
        let fraca = self.eu.clone();
        Some(crate::menu::render(m, &t, f32::from(v.width), f32::from(v.height), move |_, cx| {
            let f = fraca.clone();
            // depois do clique: a ação do item pode abrir outro menu
            cx.defer(move |cx| {
                let _ = f.update(cx, |p, cx| {
                    p.menu = None;
                    cx.notify();
                });
            });
        }))
    }

    pub(super) fn render_form(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let form = self.form.as_ref()?;
        let t = Tema::global(cx).clone();
        let v = window.viewport_size();
        let (vw, vh) = (f32::from(v.width), f32::from(v.height));
        let caixa = |largura: f32, altura: f32, x: f32, y: f32| {
            div()
                .id("form-flutuante")
                .absolute()
                .left(px(x.min(vw - largura - 8.).max(8.)))
                .top(px(y.min(vh - altura - 8.).max(8.)))
                .w(px(largura))
                .flex()
                .flex_col()
                .rounded(px(8.))
                .border_1()
                .border_color(t.linha_forte)
                .bg(t.elevado)
                .shadow_lg()
                .text_size(px(13.))
                .text_color(t.texto)
                .occlude()
                .on_mouse_down_out(cx.listener(|this, _, _, cx| this.clique_fora_do_form(cx)))
        };
        let botao = |id: &'static str, rotulo: String, perigo: bool| {
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .h(px(28.))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .bg(t.el_fundo)
                .hover(|d| d.bg(t.el_hover))
                .text_color(if perigo { t.erro } else { t.texto })
                .font_weight(FontWeight::MEDIUM)
                .child(rotulo)
        };
        Some(match form {
            Form::Renomear(r) => caixa(260., 86., r.x, r.y)
                .p(px(10.))
                .px(px(12.))
                .child(div().mb(px(6.)).text_size(px(12.)).text_color(t.apagado).child(traducao::traduzir(r.rotulo)))
                .child(Input::new(&r.campo).with_size(Size::Size(px(13. / 0.875))))
                .child(div().mt(px(6.)).text_size(px(11.5)).text_color(if r.erro { t.erro } else { t.apagado }).child(r.dica.clone()))
                .into_any_element(),
            Form::Projeto(f) => {
                let apagar = matches!(f.modo, ModoProjeto::Apagar { .. } | ModoProjeto::RemoverSala { .. });
                let (titulo, texto, ok, dica) = match &f.modo {
                    ModoProjeto::Criar { sala, .. } => (trf!("Novo grupo em {sala}", sala = sala.name), String::new(), tr!("Criar"), tr!("As conversas entram arrastando ou pelo “Nova sessão” do grupo.").to_string()),
                    ModoProjeto::Editar { projeto, .. } => (trf!("Grupo {nome}", nome = projeto.name), String::new(), tr!("Salvar"), tr!("Sem subpasta, a IDE mostra o projeto inteiro.").to_string()),
                    ModoProjeto::RemoverSala { sala, parados, projetos } => {
                        let p1 = if *parados > 0 { trn!(*parados, "{n} agente parado", "{n} agentes parados") } else { String::new() };
                        let p2 = if *projetos > 0 { trn!(*projetos, "{n} grupo", "{n} grupos") } else { String::new() };
                        let junto = if !p1.is_empty() && !p2.is_empty() { trf!("{a} e {b}", a = p1, b = p2) } else { format!("{p1}{p2}") };
                        let mut texto = if junto.is_empty() { String::new() } else { trf!("Sai junto com ele: {junto}. ", junto) };
                        if f.lixeira {
                            texto.push_str(tr!("A pasta vai para a Lixeira com tudo dentro (dá para recuperar de lá) e o Bullpen esquece as abas e o texto não salvo dele. As conversas continuam no histórico do Claude Code."));
                            (trf!("Remover o projeto {sala}?", sala = sala.name), texto, tr!("Remover e mover para a Lixeira"), String::new())
                        } else {
                            texto.push_str(tr!("As conversas continuam no histórico e nada é apagado da pasta. Ele volta se uma sessão abrir lá de novo."));
                            (trf!("Remover o projeto {sala}?", sala = sala.name), texto, tr!("Remover"), String::new())
                        }
                    }
                    ModoProjeto::Apagar { projeto, conversas } => {
                        let texto = if *conversas > 0 {
                            trn!(*conversas, "{n} conversa volta para “Sem grupo”. Nenhuma conversa é apagada.", "{n} conversas voltam para “Sem grupo”. Nenhuma conversa é apagada.")
                        } else {
                            tr!("O grupo está vazio. Nenhuma conversa é apagada.").into()
                        };
                        (trf!("Apagar o grupo {nome}?", nome = projeto.name), texto, tr!("Apagar"), String::new())
                    }
                };
                let (dica, erro) = match &f.erro {
                    Some(e) => (e.clone(), true),
                    None => (dica, false),
                };
                // Remover projeto: a caixa de mandar a pasta junto para a lixeira (parada, com o motivo, quando não pode)
                let lixeira = match &f.modo {
                    ModoProjeto::RemoverSala { sala, .. } => {
                        let motivo = self.motivo_da_lixeira(sala, cx);
                        let (pode, on) = (motivo.is_none(), f.lixeira);
                        Some(
                            div()
                                .id("form-lixeira")
                                .debug_selector(|| "form-lixeira".into())
                                .flex()
                                .items_start()
                                .gap(px(8.))
                                .text_size(px(12.))
                                .text_color(if pode { t.texto } else { t.apagado })
                                .when(pode && !f.enviando, |d| d.cursor_pointer().on_click(cx.listener(|this, _, _, cx| this.alternar_lixeira(cx))))
                                .child(
                                    div()
                                        .mt(px(2.))
                                        .flex_none()
                                        .size(px(14.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(px(3.))
                                        .border_1()
                                        .border_color(if on { t.foco } else { t.linha_forte })
                                        .when(on, |d| d.bg(t.foco).child(icone("check").size(px(11.)).text_color(gpui::white())))
                                        .when(!pode, |d| d.opacity(0.5)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .min_w_0()
                                        .child(tr!("Mover também a pasta para a Lixeira"))
                                        .child(div().truncate().text_color(t.apagado).child(sala.path.clone()))
                                        .children(motivo.map(|m| div().text_color(t.apagado).child(m))),
                                ),
                        )
                    }
                    _ => None,
                };
                caixa(300., if lixeira.is_some() { 200. } else if apagar { 130. } else { 170. }, f.x, f.y)
                    .p(px(12.))
                    .gap(px(8.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).truncate().child(titulo))
                    .when(!apagar, |d| {
                        d.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .child(Input::new(&f.nome).with_size(Size::Size(px(13. / 0.875))))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .child(div().flex_1().min_w_0().child(Input::new(&f.pasta).with_size(Size::Size(px(13. / 0.875)))))
                                        .child(botao("form-procurar", tr!("Procurar…").into(), false).on_click(cx.listener(|this, _, window, cx| this.procurar_subpasta(window, cx)))),
                                ),
                        )
                    })
                    .when(!texto.is_empty(), |d| d.child(div().text_size(px(12.)).text_color(t.apagado).child(texto)))
                    .children(lixeira)
                    .when(!dica.is_empty(), |d| d.child(div().text_size(px(12.)).text_color(if erro { t.erro } else { t.apagado }).child(dica)))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(6.))
                            .child(botao("form-cancelar", tr!("Cancelar").into(), false).on_click(cx.listener(|this, _, _, cx| {
                                this.form = None;
                                cx.notify();
                            })))
                            .child(botao("form-ok", ok.into(), apagar).on_click(cx.listener(|this, _, _, cx| this.confirmar_form(cx)))),
                    )
                    .into_any_element()
            }
        })
    }
}

#[cfg(test)]
mod testes {
    use super::{motivo_sem_lixeira, pasta_escolhida, subpasta_de};

    #[test]
    fn quando_a_pasta_do_projeto_pode_ir_para_a_lixeira() {
        let raiz = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/teste/lixeira-regra").join(std::process::id().to_string());
        let _ = std::fs::remove_dir_all(&raiz);
        let (proj, casa) = (raiz.join("proj"), raiz.join("casa"));
        std::fs::create_dir_all(proj.join("sub")).unwrap();
        std::fs::create_dir_all(casa.join("dados")).unwrap();
        let s = |p: &std::path::Path| p.to_string_lossy().to_string();
        let protegidas = [s(&casa), s(&casa.join("dados"))];
        let outro = |nome: &str, p: &std::path::Path| (nome.to_string(), s(p));
        // a pasta comum pode; a mesma pasta escrita de outro jeito na lista dos outros não conta
        assert_eq!(motivo_sem_lixeira(&s(&proj), &protegidas, &[outro("Vizinho", &raiz.join("vizinho"))]), None);
        assert_eq!(motivo_sem_lixeira(&s(&proj), &protegidas, &[outro("Igual", &proj)]), None);
        // outro projeto dentro dela: não
        assert!(motivo_sem_lixeira(&s(&proj), &protegidas, &[outro("Sub", &proj.join("sub"))]).is_some_and(|m| m.contains("Sub")));
        // a pasta pessoal, uma que a contém, a raiz do disco e a que não existe: não
        assert!(motivo_sem_lixeira(&s(&casa), &protegidas, &[]).is_some());
        assert!(motivo_sem_lixeira(&s(&raiz), &protegidas, &[]).is_some());
        let disco = proj.ancestors().last().unwrap().to_path_buf();
        assert!(motivo_sem_lixeira(&s(&disco), &[], &[]).is_some());
        assert!(motivo_sem_lixeira(&s(&raiz.join("nao-existe")), &protegidas, &[]).is_some());
        assert!(motivo_sem_lixeira("relativa", &protegidas, &[]).is_some());
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn pasta_escolhida_sem_o_prefixo_do_windows() {
        let p = |s: &str| pasta_escolhida(std::path::Path::new(s));
        assert_eq!(p(r"\\?\C:\Projetos\Meu Código"), r"C:\Projetos\Meu Código");
        assert_eq!(p(r"\\?\UNC\servidor\pasta"), r"\\servidor\pasta");
        assert_eq!(p("/home/x/Análise"), "/home/x/Análise");
    }

    #[test]
    fn subpasta_escolhida() {
        let raiz = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/teste/subpasta-teste");
        let _ = std::fs::remove_dir_all(&raiz);
        let (sala, fora) = (raiz.join("sala"), raiz.join("fora"));
        std::fs::create_dir_all(sala.join("web").join("app")).unwrap();
        std::fs::create_dir_all(&fora).unwrap();
        assert_eq!(subpasta_de(&sala, &sala.join("web").join("app")).as_deref(), Some("web/app"));
        assert_eq!(subpasta_de(&sala, &sala).as_deref(), Some(""));
        assert_eq!(subpasta_de(&sala, &fora), None);
        // "sala-2" começa com o nome da sala, mas não fica dentro dela
        std::fs::create_dir_all(raiz.join("sala-2")).unwrap();
        assert_eq!(subpasta_de(&sala, &raiz.join("sala-2")), None);
        let _ = std::fs::remove_dir_all(&raiz);
    }
}
