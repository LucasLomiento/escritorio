//! "Corrigir com o Claude" e "Resolver conflitos com o Claude", como na extensão do VS Code: a IDE monta o pedido (o
//! erro do servidor de linguagem num ponto do arquivo, ou os arquivos em conflito de um merge parado) e a janela
//! principal o manda para a conversa nativa aberta na pasta (`principal/pedidos_claude.rs`). As menções (`@arquivo#L12`)
//! saem relativas à pasta da sessão que recebe, como as que a caixa da conversa completa.

use gpui::{App, Global};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// O que pedir ao Claude.
#[derive(Clone, Debug, PartialEq)]
pub enum Pedido {
    /// Um diagnóstico do servidor de linguagem: o arquivo (absoluto), a linha e a coluna (a partir de 1), a mensagem, a
    /// fonte com o código (`rustc(E0308)`) e se é erro (senão, aviso).
    Diagnostico { arquivo: PathBuf, linha: u32, coluna: u32, mensagem: String, fonte: Option<String>, erro: bool },
    /// Um merge (rebase, cherry-pick, revert) parado em conflito: a raiz do repositório, os arquivos em conflito
    /// (relativos a ela) e a operação ("merge", "rebase"…).
    Conflitos { raiz: PathBuf, arquivos: Vec<String>, operacao: &'static str },
}

/// Uma menção da caixa da conversa (`@caminho`, com `#L12`), relativa a `cwd` quando o arquivo está dentro dela.
pub fn mencao(arquivo: &Path, cwd: &Path, linha: Option<u32>) -> String {
    let rel = arquivo.strip_prefix(cwd).ok().filter(|r| !r.as_os_str().is_empty()).unwrap_or(arquivo);
    let c = rel.to_string_lossy().replace('\\', "/");
    let c = if c.chars().any(char::is_whitespace) { format!("\"{c}\"") } else { c };
    match linha {
        Some(l) => format!("@{c}#L{l}"),
        None => format!("@{c}"),
    }
}

impl Pedido {
    /// A pasta onde procurar a conversa (a do arquivo, ou a raiz do repositório).
    pub fn pasta(&self) -> &Path {
        match self {
            Pedido::Diagnostico { arquivo, .. } => arquivo.parent().unwrap_or(arquivo),
            Pedido::Conflitos { raiz, .. } => raiz,
        }
    }

    /// O prompt, com as menções relativas à pasta `cwd` da sessão que recebe.
    pub fn texto(&self, cwd: &Path) -> String {
        match self {
            Pedido::Diagnostico { arquivo, linha, coluna, mensagem, fonte, erro } => {
                let mencao = mencao(arquivo, cwd, Some(*linha));
                let (linha, coluna) = (*linha, *coluna);
                let mut t = if *erro {
                    trf!("Corrija este erro em {mencao} (linha {linha}, coluna {coluna}):", mencao, linha, coluna)
                } else {
                    trf!("Corrija este aviso em {mencao} (linha {linha}, coluna {coluna}):", mencao, linha, coluna)
                };
                t.push_str("\n\n");
                t.push_str(mensagem.trim());
                if let Some(f) = fonte.as_deref().filter(|f| !f.is_empty()) {
                    t.push_str(&format!(" [{f}]"));
                }
                t
            }
            Pedido::Conflitos { raiz, arquivos, operacao } => {
                let lista: Vec<String> = arquivos.iter().map(|a| format!("- {}", mencao(&raiz.join(a), cwd, None))).collect();
                let lista = lista.join("\n");
                trf!(
                    "O {operacao} parou com conflitos. Resolva os conflitos destes arquivos: tire os marcadores (<<<<<<<, =======, >>>>>>>) ficando com o que faz sentido das duas versões, confira que o código continua certo e marque cada arquivo como resolvido com git add. Não faça o commit.\n\n{lista}",
                    operacao = *operacao,
                    lista
                )
            }
        }
    }
}

/// Quem manda o pedido: a janela principal. `Err`: o porquê de não ter ido (aparece num aviso).
pub type Mandar = Rc<dyn Fn(Pedido, &mut App) -> Result<(), String>>;

pub struct PedirAoClaude(pub Mandar);

impl Global for PedirAoClaude {}

/// Manda o pedido para a conversa nativa da pasta. `Err`: não foi (sem conversa nativa aberta ali, por exemplo).
pub fn pedir(p: Pedido, cx: &mut App) -> Result<(), String> {
    match cx.try_global::<PedirAoClaude>().map(|g| g.0.clone()) {
        Some(f) => f(p, cx),
        None => Err(tr!("Nenhuma conversa nativa aberta neste projeto: abra uma (Abrir sessões em: Conversa) e tente de novo.").into()),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn mencoes_relativas_a_pasta_da_sessao() {
        let raiz = Path::new("/proj");
        assert_eq!(mencao(Path::new("/proj/src/main.rs"), raiz, Some(42)), "@src/main.rs#L42");
        assert_eq!(mencao(Path::new("/proj/a b.rs"), raiz, None), "@\"a b.rs\"");
        // fora da pasta da sessão: o caminho inteiro
        assert_eq!(mencao(Path::new("/outro/x.rs"), raiz, None), "@/outro/x.rs");
    }

    #[test]
    fn prompt_do_diagnostico() {
        let p = Pedido::Diagnostico { arquivo: "/proj/src/main.rs".into(), linha: 42, coluna: 5, mensagem: "mismatched types\n".into(), fonte: Some("rustc(E0308)".into()), erro: true };
        assert_eq!(p.pasta(), Path::new("/proj/src"));
        assert_eq!(p.texto(Path::new("/proj")), "Corrija este erro em @src/main.rs#L42 (linha 42, coluna 5):\n\nmismatched types [rustc(E0308)]");
        let aviso = Pedido::Diagnostico { arquivo: "/proj/src/main.rs".into(), linha: 1, coluna: 1, mensagem: "unused".into(), fonte: None, erro: false };
        assert_eq!(aviso.texto(Path::new("/proj/src")), "Corrija este aviso em @main.rs#L1 (linha 1, coluna 1):\n\nunused");
    }

    #[test]
    fn prompt_dos_conflitos() {
        let p = Pedido::Conflitos { raiz: "/proj".into(), arquivos: vec!["src/a.rs".into(), "b.toml".into()], operacao: "merge" };
        assert_eq!(p.pasta(), Path::new("/proj"));
        let t = p.texto(Path::new("/proj"));
        assert!(t.starts_with("O merge parou com conflitos."), "{t}");
        assert!(t.ends_with("\n\n- @src/a.rs\n- @b.toml"), "{t}");
        assert!(t.contains("Não faça o commit."));
    }
}
