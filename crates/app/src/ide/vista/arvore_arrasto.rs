//! Arrastar e soltar na árvore de arquivos, como no VS Code: um item (ou a seleção, se ele faz parte dela) solto numa
//! pasta vai para ela; num arquivo, para a pasta dele; no vazio, para a pasta de cima. A pasta de destino fica realçada
//! com o que tem dentro, e uma pasta fechada abre com o mouse parado em cima dela. Com Ctrl (ou Alt) ao soltar, copia.
//! Mover pergunta antes ("Não perguntar de novo" vai para as preferências); nome que já existe no destino pergunta
//! Substituir (o que estava lá vai para a lixeira) / Manter os dois (`nome (1).ext`) / Cancelar. Uma pasta não entra
//! nela mesma, soltar onde já está não faz nada e tudo passa pela trava de escrita (`escrita.rs`): nada sai da sala.
//! Depois de mover, as abas seguem o caminho novo (com o texto não salvo), os servidores de linguagem ficam sabendo e
//! o git é relido.
//!
//! Arquivos e pastas arrastados de fora (o Explorador do Windows, o Finder, o Nautilus) chegam do mesmo jeito: a pasta
//! embaixo do mouse fica realçada e, ao soltar, eles são copiados para ela como no Colar (nome repetido ganha um nome
//! livre, `nome-1.ext`), como no VS Code.
//!
//! Com o mouse perto da borda de cima ou de baixo da árvore durante o arrasto, ela rola sozinha (mais rápido quanto
//! mais perto da borda), até o arrasto acabar ou o mouse sair da faixa.

use super::*;
use gpui::{DragMoveEvent, Task};

/// Quanto tempo parado em cima de uma pasta fechada até ela abrir.
pub(super) const ABRIR_PASTA_MS: u64 = 600;
/// A faixa perto da borda da árvore em que o arrasto faz ela rolar.
pub(super) const BORDA_ROLAGEM: f32 = 28.;
/// O máximo que a árvore rola a cada passo (com o mouse na borda), e o intervalo dos passos.
const PASSO_ROLAGEM: f32 = 14.;
const INTERVALO_ROLAGEM_MS: u64 = 16;

/// Quanto a árvore rola a cada passo com o mouse em `y` (negativo: para cima), numa árvore de `topo` a `base`.
pub(super) fn velocidade_na_borda(y: f32, topo: f32, base: f32) -> f32 {
    if base - topo < BORDA_ROLAGEM * 3. {
        return 0.;
    }
    let perto = |d: f32| (1. - d.max(0.) / BORDA_ROLAGEM).clamp(0., 1.);
    if y < topo + BORDA_ROLAGEM {
        -PASSO_ROLAGEM * perto(y - topo).max(0.15)
    } else if y > base - BORDA_ROLAGEM {
        PASSO_ROLAGEM * perto(base - y).max(0.15)
    } else {
        0.
    }
}

/// O arrasto de itens da árvore em andamento.
#[derive(Default)]
pub(super) struct Estado {
    /// Onde os itens cairiam se soltar agora (a pasta, relativa à sala) e se vale soltar ali (o realce só aparece
    /// quando vale).
    alvo: Option<(String, bool)>,
    /// O que este movimento do mouse achou: dentro da árvore e a linha embaixo do mouse (a pasta de destino e, se for
    /// uma pasta fechada, ela). O fundo da árvore recebe o movimento antes das linhas; a conta fecha depois dos dois.
    no_fundo: bool,
    linha: Option<(String, Option<String>)>,
    /// A pasta fechada com o mouse parado em cima e a vez (um movimento para fora e de volta recomeça a conta).
    pairando: Option<(String, u64)>,
    vez: u64,
    /// A velocidade da rolagem perto da borda (0: parada) e o passo que a faz.
    velocidade: f32,
    rolagem: Option<Task<()>>,
}

/// O que fazer com um nome que já existe no destino.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Conflito {
    /// O que estava no destino vai para a lixeira.
    Substituir,
    /// O item chega com outro nome (`nome (1).ext`).
    ManterOsDois,
}

/// Por que soltar ali não vale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Recusa {
    /// Mover para a pasta onde todos já estão: não faz nada.
    MesmoLugar,
    /// Uma pasta para dentro dela mesma ou de uma subpasta.
    DentroDeSi,
}

/// Os itens sem os que estão dentro de outro item da lista (a pasta já leva o que tem dentro), em ordem.
pub(super) fn so_os_de_cima(itens: &[String]) -> Vec<String> {
    let mut v: Vec<String> = itens.iter().filter(|c| !c.is_empty()).cloned().collect();
    v.sort();
    v.dedup();
    let todos = v.clone();
    v.retain(|c| !todos.iter().any(|o| o != c && c.starts_with(&format!("{o}/"))));
    v
}

/// Confere o destino `dir`: uma pasta não entra nela mesma nem numa subpasta (nem copiando); mover para a pasta onde o
/// item já está o deixa de fora (todos assim: não faz nada). Devolve os itens que vão.
pub(super) fn conferir(itens: &[String], dir: &str, copiar: bool) -> Result<Vec<String>, Recusa> {
    if itens.iter().any(|c| dir == c || dir.starts_with(&format!("{c}/"))) {
        return Err(Recusa::DentroDeSi);
    }
    let vao: Vec<String> = itens.iter().filter(|c| copiar || pai(c) != dir).cloned().collect();
    if vao.is_empty() {
        return Err(Recusa::MesmoLugar);
    }
    Ok(vao)
}

/// O caminho de `nome` dentro de `dir`.
fn em(dir: &str, nome: &str) -> String {
    if dir.is_empty() { nome.to_string() } else { format!("{dir}/{nome}") }
}

/// Como aparece o nome de uma pasta na pergunta (a de cima: o nome do projeto).
fn nome_da_pasta(dir: &str, projeto: &str) -> String {
    if dir.is_empty() { projeto.to_string() } else { nome_de(dir) }
}

impl Ide {
    /// A pasta realçada agora (arrastando itens da árvore para um destino que vale).
    pub(super) fn zona_do_arrasto(&self) -> Option<&str> {
        self.arrasto_arvore.alvo.as_ref().filter(|(_, vale)| *vale).map(|(d, _)| d.as_str())
    }

    /// O destino marcado agora (vale ou não), para os testes.
    #[cfg(test)]
    pub(super) fn alvo_do_arrasto(&self) -> Option<(String, bool)> {
        self.arrasto_arvore.alvo.clone()
    }

    /// O arrasto passou pela árvore (o fundo recebe antes das linhas): guarda se o mouse está dentro dela e fecha a
    /// conta depois que as linhas disserem se ele está numa delas.
    pub(super) fn arrasto_no_fundo(&mut self, ev: &DragMoveEvent<crate::ide::ArrastoArquivo>, window: &mut Window, cx: &mut Context<Self>) {
        self.rolar_perto_da_borda(ev.event.position.y, cx);
        let daqui = ev.drag(cx).da_arvore.as_ref().is_some_and(|(sala, _)| *sala == self.raiz);
        self.arrasto_arvore.no_fundo = daqui && ev.bounds.contains(&ev.event.position);
        self.arrasto_arvore.linha = None;
        let itens = ev.drag(cx).da_arvore.as_ref().map(|(_, i)| i.clone()).unwrap_or_default();
        cx.defer_in(window, move |this, window, cx| this.decidir_alvo(&itens, false, window, cx));
    }

    /// Arquivos de fora passando pela árvore: como o arrasto de dentro, mas sempre copiando.
    pub(super) fn de_fora_no_fundo(&mut self, ev: &DragMoveEvent<gpui::ExternalPaths>, window: &mut Window, cx: &mut Context<Self>) {
        self.rolar_perto_da_borda(ev.event.position.y, cx);
        self.arrasto_arvore.no_fundo = ev.bounds.contains(&ev.event.position);
        self.arrasto_arvore.linha = None;
        cx.defer_in(window, move |this, window, cx| this.decidir_alvo(&[], true, window, cx));
    }

    /// O mouse do arrasto em `y`: perto da borda, a árvore rola sozinha (um passo a cada 16 ms enquanto o arrasto
    /// durar e o mouse ficar ali).
    fn rolar_perto_da_borda(&mut self, y: gpui::Pixels, cx: &mut Context<Self>) {
        let b = self.rolagem_lado.bounds();
        self.arrasto_arvore.velocidade = velocidade_na_borda(f32::from(y), f32::from(b.top()), f32::from(b.bottom()));
        if self.arrasto_arvore.velocidade == 0. || self.arrasto_arvore.rolagem.is_some() {
            return;
        }
        self.arrasto_arvore.rolagem = Some(cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(INTERVALO_ROLAGEM_MS)).await;
            let seguir = this
                .update(cx, |ide: &mut Ide, cx| {
                    let v = ide.arrasto_arvore.velocidade;
                    if v == 0. || !cx.has_active_drag() {
                        ide.arrasto_arvore.rolagem = None;
                        return false;
                    }
                    let h = &ide.rolagem_lado;
                    let (o, max) = (h.offset(), h.max_offset());
                    let y = (o.y - px(v)).clamp(-max.y, px(0.));
                    if y != o.y {
                        h.set_offset(point(o.x, y));
                        cx.notify();
                    }
                    true
                })
                .unwrap_or(false);
            if !seguir {
                break;
            }
        }));
    }

    /// O mouse do arrasto está em cima da linha `c`: a pasta dela (ou a do arquivo) é o destino.
    pub(super) fn arrasto_na_linha(&mut self, c: &str, tipo: Tipo) {
        let (dir, fechada) = match tipo {
            Tipo::Pasta => (c.to_string(), (!self.abertas.contains(c)).then(|| c.to_string())),
            _ => (pai(c), None),
        };
        self.arrasto_arvore.linha = Some((dir, fechada));
    }

    /// Depois do movimento: o destino é a linha embaixo do mouse ou, no vazio, a pasta de cima; fora da árvore, nenhum.
    /// Parado numa pasta fechada, ela abre depois de `ABRIR_PASTA_MS`. `de_fora`: arquivos de fora da janela (vão
    /// copiados para qualquer pasta da sala).
    fn decidir_alvo(&mut self, itens: &[String], de_fora: bool, window: &mut Window, cx: &mut Context<Self>) {
        let linha = self.arrasto_arvore.linha.take();
        let (dir, fechada) = match (self.arrasto_arvore.no_fundo, linha) {
            (false, _) => (None, None),
            (true, Some((d, f))) => (Some(d), f),
            (true, None) => (Some(self.pasta_foco()), None),
        };
        let copiar = {
            let m = window.modifiers();
            m.control || m.alt
        };
        let alvo = dir.map(|d| {
            let vale = (de_fora || conferir(&so_os_de_cima(itens), &d, copiar).is_ok()) && resolver_dentro(&self.raiz, &d).is_some_and(|p| p.is_dir());
            (d, vale)
        });
        let e = &mut self.arrasto_arvore;
        let mudou = e.alvo != alvo;
        e.alvo = alvo;
        match fechada {
            Some(p) if e.pairando.as_ref().is_none_or(|(x, _)| *x != p) || mudou => {
                e.vez += 1;
                let vez = e.vez;
                e.pairando = Some((p.clone(), vez));
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_millis(ABRIR_PASTA_MS)).await;
                    let _ = this.update(cx, |ide: &mut Ide, cx| ide.abrir_pairando(&p, vez, cx));
                })
                .detach();
            }
            Some(_) => {}
            None => e.pairando = None,
        }
        if mudou {
            cx.notify();
        }
    }

    /// O tempo de parar em cima da pasta fechada passou: se o mouse continua nela, ela abre.
    fn abrir_pairando(&mut self, p: &str, vez: u64, cx: &mut Context<Self>) {
        let ainda = self.arrasto_arvore.pairando.as_ref().is_some_and(|(x, v)| x == p && *v == vez);
        if !ainda || !cx.has_active_drag() {
            return;
        }
        self.arrasto_arvore.pairando = None;
        if self.abertas.insert(p.to_string()) {
            self.carregar_pasta(p, cx);
        }
        cx.notify();
    }

    /// O arrasto acabou fora da árvore (ou foi cancelado): nada fica marcado.
    pub(super) fn limpar_arrasto_arvore(&mut self) {
        if self.arrasto_arvore.alvo.is_some() || self.arrasto_arvore.pairando.is_some() {
            self.arrasto_arvore = Estado { vez: self.arrasto_arvore.vez, ..Default::default() };
        }
    }

    /// Soltou na árvore: os itens arrastados (desta sala) vão para o destino marcado; com Ctrl (ou Alt), copiados.
    pub(super) fn soltar_na_arvore(&mut self, a: &crate::ide::ArrastoArquivo, window: &mut Window, cx: &mut Context<Self>) {
        let alvo = self.arrasto_arvore.alvo.take();
        self.limpar_arrasto_arvore();
        let (Some((dir, _)), Some((sala, itens))) = (alvo, a.da_arvore.as_ref()) else {
            cx.notify();
            return;
        };
        if *sala != self.raiz {
            cx.notify();
            return;
        }
        let m = window.modifiers();
        self.levar(itens.clone(), dir, m.control || m.alt, cx);
        cx.notify();
    }

    /// Soltou arquivos de fora na árvore: vão copiados para o destino marcado, como no Colar.
    pub(super) fn soltar_de_fora(&mut self, p: &gpui::ExternalPaths, cx: &mut Context<Self>) {
        let alvo = self.arrasto_arvore.alvo.take();
        self.limpar_arrasto_arvore();
        if let Some((dir, true)) = alvo {
            self.copiar_de_fora(p.paths().to_vec(), dir, cx);
        }
        cx.notify();
    }

    /// Leva `itens` para a pasta `dir` (movendo ou copiando): confere, pergunta antes de mover (se a preferência
    /// manda) e trata os nomes que já existem lá.
    pub(super) fn levar(&mut self, itens: Vec<String>, dir: String, copiar: bool, cx: &mut Context<Self>) {
        let itens = match conferir(&so_os_de_cima(&itens), &dir, copiar) {
            Ok(v) => v,
            Err(Recusa::MesmoLugar) => return,
            Err(Recusa::DentroDeSi) => {
                self.aviso(tr!("Não dá para mover uma pasta para dentro dela mesma.").into());
                return;
            }
        };
        // o destino tem de ser uma pasta da sala (a trava de escrita confere de novo cada item)
        if !resolver_dentro(&self.raiz, &dir).is_some_and(|p| p.is_dir()) {
            self.aviso(trf!("{pasta} não é uma pasta", pasta = dir));
            return;
        }
        if copiar || !crate::preferencias::Preferencias::global(cx).confirmar_arrastar {
            self.levar_conferido(itens, dir, copiar, cx);
            return;
        }
        let pasta = nome_da_pasta(&dir, &self.nome);
        let titulo = if itens.len() == 1 { trf!("Mover {nome} para {pasta}?", nome = nome_de(&itens[0]), pasta) } else { trf!("Mover {n} itens para {pasta}?", n = itens.len(), pasta) };
        let (i2, d2) = (itens.clone(), dir.clone());
        self.menu = None;
        self.confirmacao = Some(Confirmacao {
            titulo,
            texto: String::new(),
            botao: tr!("Mover").into(),
            acao: Rc::new(move |ide, cx| ide.levar_conferido(i2.clone(), d2.clone(), false, cx)),
            outra: None,
            nao_perguntar: Some((false, Rc::new(|_, cx| crate::preferencias::Preferencias::mudar(cx, |p| p.confirmar_arrastar = false)))),
            neutro: true,
        });
        cx.notify();
    }

    /// Os itens que já têm um de mesmo nome em `dir` (copiar para a própria pasta não conta: ganha outro nome).
    fn nomes_repetidos(&self, itens: &[String], dir: &str, copiar: bool) -> Vec<String> {
        let Some(base) = resolver_dentro(&self.raiz, dir) else { return Vec::new() };
        itens.iter().filter(|c| !(copiar && pai(c) == dir) && base.join(nome_de(c)).symlink_metadata().is_ok()).cloned().collect()
    }

    /// Depois da pergunta de mover: com nomes que já existem no destino, pergunta o que fazer com eles.
    fn levar_conferido(&mut self, itens: Vec<String>, dir: String, copiar: bool, cx: &mut Context<Self>) {
        let repetidos = self.nomes_repetidos(&itens, &dir, copiar);
        if repetidos.is_empty() {
            self.executar_levar(&itens, &dir, copiar, None, cx);
            return;
        }
        let pasta = nome_da_pasta(&dir, &self.nome);
        let titulo = if repetidos.len() == 1 {
            trf!("Já existe {nome} em {pasta}. Substituir?", nome = nome_de(&repetidos[0]), pasta)
        } else {
            trf!("Já existem {n} itens com esses nomes em {pasta}. Substituir?", n = repetidos.len(), pasta)
        };
        let (i1, d1, i2, d2) = (itens.clone(), dir.clone(), itens, dir);
        self.confirmacao = Some(Confirmacao {
            titulo,
            texto: tr!("Substituir manda o que está lá para a lixeira. Manter os dois dá outro nome ao que chega, como “nome (1)”.").into(),
            botao: tr!("Substituir").into(),
            acao: Rc::new(move |ide, cx| ide.executar_levar(&i1, &d1, copiar, Some(Conflito::Substituir), cx)),
            outra: Some((tr!("Manter os dois").into(), Rc::new(move |ide, cx| ide.executar_levar(&i2, &d2, copiar, Some(Conflito::ManterOsDois), cx)))),
            nao_perguntar: None,
            neutro: false,
        });
        cx.notify();
    }

    /// Move (ou copia) cada item para `dir`, pela trava de escrita. O nome que já existe lá segue `conflito`; sem ele
    /// (apareceu depois da pergunta), o item fica onde está. Para no primeiro erro (o que já foi fica).
    pub(super) fn executar_levar(&mut self, itens: &[String], dir: &str, copiar: bool, conflito: Option<Conflito>, cx: &mut Context<Self>) {
        let mut pares: Vec<(String, String)> = Vec::new();
        for de in itens {
            let nome = nome_de(de);
            let mut para = em(dir, &nome);
            let existe = resolver_dentro(&self.raiz, dir).is_some_and(|b| b.join(&nome).symlink_metadata().is_ok());
            if existe {
                let pasta = resolver_dentro(&self.raiz, de).is_some_and(|p| p.is_dir());
                if (copiar && pai(de) == dir) || conflito == Some(Conflito::ManterOsDois) {
                    para = em(dir, &escrita::nome_livre_dos_dois(&self.raiz, dir, &nome, pasta));
                } else if conflito == Some(Conflito::Substituir) {
                    if let Err(e) = self.tirar_do_caminho(de, &para, cx) {
                        self.aviso(e);
                        break;
                    }
                } else {
                    continue;
                }
            }
            let r = if copiar { escrita::copiar_como(&self.raiz, de, &para) } else { escrita::renomear(&self.raiz, de, &para) };
            match r {
                Ok(n) => pares.push((de.clone(), n)),
                Err(e) => {
                    self.aviso(if copiar { trf!("Não copiou {nome}: {e}", nome, e) } else { trf!("Não moveu {nome}: {e}", nome, e) });
                    break;
                }
            }
        }
        if pares.is_empty() {
            cx.notify();
            return;
        }
        if !copiar {
            // as abas, o texto não salvo guardado, a seleção e as pastas abertas seguem o caminho novo
            self.depois_de_mover(&pares, cx);
        }
        // o Ctrl+Z na árvore desfaz (`desfazer_arvore.rs`)
        self.lembrar_feito(if copiar { super::desfazer_arvore::Feito::Criados(pares.iter().map(|(_, p)| p.clone()).collect()) } else { super::desfazer_arvore::Feito::Movidos(pares.clone()) });
        lsp::avisar_movidos(&self.raiz, &pares, copiar, cx);
        // a pasta de destino abre para mostrar o que chegou, já selecionado
        if !dir.is_empty() {
            self.abertas.insert(dir.to_string());
        }
        self.carregar_pasta(dir, cx);
        self.selecao = pares.iter().map(|(_, p)| p.clone()).collect();
        self.ancora = pares.first().map(|(_, p)| p.clone());
        self.arquivos = None;
        self.reler_git(cx);
        cx.notify();
    }

    /// "Substituir": o que ocupa `para` vai para a lixeira (e as abas dele sem mudança fecham). Não vale se o item
    /// arrastado está dentro dele, nem se ele está aberto com alterações não salvas.
    fn tirar_do_caminho(&mut self, de: &str, para: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let nome = nome_de(para);
        if de.starts_with(&format!("{para}/")) {
            return Err(trf!("Não dá para substituir {nome}: o que você arrastou está dentro dele.", nome));
        }
        let dentro = |c: &str| c == para || c.starts_with(&format!("{para}/"));
        if self.abas.iter().any(|a| a.diff.is_none() && a.sujo && dentro(&a.caminho)) {
            return Err(trf!("{nome} está aberto com alterações não salvas: salve ou feche antes de substituir.", nome));
        }
        let foram = escrita::para_lixeira(&self.raiz, &[para.to_string()])?;
        self.esquecer_itens(&foram, cx);
        Ok(())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn rola_perto_da_borda_mais_rapido_na_beira() {
        assert_eq!(velocidade_na_borda(300., 100., 600.), 0.);
        assert!(velocidade_na_borda(101., 100., 600.) < velocidade_na_borda(120., 100., 600.));
        assert!(velocidade_na_borda(120., 100., 600.) < 0.);
        assert!(velocidade_na_borda(599., 100., 600.) > velocidade_na_borda(580., 100., 600.));
        // fora da árvore (o mouse passou da borda) rola no máximo
        assert_eq!(velocidade_na_borda(50., 100., 600.), -PASSO_ROLAGEM);
        // árvore baixa demais: não rola
        assert_eq!(velocidade_na_borda(101., 100., 150.), 0.);
    }

    fn v(x: &[&str]) -> Vec<String> {
        x.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_pasta_leva_o_que_tem_dentro() {
        assert_eq!(so_os_de_cima(&v(&["a/b.txt", "a", "c.txt", "ab/x"])), v(&["a", "ab/x", "c.txt"]));
    }

    #[test]
    fn destinos_que_nao_valem() {
        assert_eq!(conferir(&v(&["a"]), "a", false), Err(Recusa::DentroDeSi));
        assert_eq!(conferir(&v(&["a"]), "a/b/c", true), Err(Recusa::DentroDeSi));
        assert_eq!(conferir(&v(&["a/x.txt"]), "a", false), Err(Recusa::MesmoLugar));
        // copiar para a mesma pasta vale (sai com outro nome)
        assert_eq!(conferir(&v(&["a/x.txt"]), "a", true), Ok(v(&["a/x.txt"])));
        // dos que já estão lá, só os outros vão
        assert_eq!(conferir(&v(&["a/x.txt", "y.txt"]), "a", false), Ok(v(&["y.txt"])));
        // "ab" não está dentro de "a"
        assert_eq!(conferir(&v(&["a"]), "ab", false), Ok(v(&["a"])));
        assert_eq!(conferir(&v(&["a/b"]), "", false), Ok(v(&["a/b"])));
    }
}
