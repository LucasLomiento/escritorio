//! O caminho de uma ferramenta na conversa nativa (Edit, Write, MultiEdit, NotebookEdit e Read) abre na IDE com um
//! clique, como na extensão do VS Code: a edição abre o diff do git do arquivo (ou, sem diff, o arquivo na linha do
//! trecho novo); a leitura abre o arquivo na linha de onde ele começou a ler. O resto do cabeçalho segue abrindo e
//! fechando o detalhe.

use std::path::{Path, PathBuf};

/// O que o clique no caminho faz, pelo nome da ferramenta: `Some(true)` = edição (diff, se houver); `Some(false)` =
/// leitura (o arquivo); `None` = o caminho não abre (outras ferramentas).
pub fn tipo(ferramenta: &str) -> Option<bool> {
    match ferramenta {
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => Some(true),
        "Read" => Some(false),
        _ => None,
    }
}

/// A linha de onde o Read começou (o `offset` dos argumentos, em JSON na entrada).
pub fn linha_do_read(entrada: Option<&str>) -> Option<u32> {
    let e = entrada?;
    let i = e.find("\"offset\"")?;
    let resto = e[i + "\"offset\"".len()..].trim_start().strip_prefix(':')?.trim_start();
    let n: String = resto.chars().take_while(char::is_ascii_digit).collect();
    n.parse::<u32>().ok().filter(|&n| n > 0)
}

/// O trecho novo da edição: a primeira linha "+ " com texto (a entrada é o diff "- antes" / "+ depois").
pub fn trecho_novo(entrada: Option<&str>) -> Option<&str> {
    entrada?.lines().filter_map(|l| l.strip_prefix("+ ")).find(|l| !l.trim().is_empty() && l.trim() != "…")
}

/// A linha (de 1 em diante) em que o trecho aparece no arquivo; a primeira, se aparece mais de uma vez.
pub fn linha_do_trecho(conteudo: &str, trecho: &str) -> Option<u32> {
    let t = trecho.trim();
    if t.is_empty() {
        return None;
    }
    conteudo.lines().position(|l| l.contains(t)).map(|i| i as u32 + 1)
}

/// O que abrir: o arquivo (absoluto), se é uma edição (o diff primeiro) e a linha e a coluna.
pub type Destino = (PathBuf, bool, Option<(u32, u32)>);

/// O arquivo da ferramenta e a posição para abrir: o caminho dos argumentos (relativo à pasta da sessão) tem que existir
/// e ser um arquivo; a linha vem do `offset` do Read ou, na edição, do trecho novo procurado no arquivo.
pub fn destino(ferramenta: &str, args: &str, entrada: Option<&str>, cwd: &Path) -> Option<Destino> {
    let edicao = tipo(ferramenta)?;
    let texto = args.trim();
    // cortado no título ("…"): não dá para saber o caminho inteiro
    if texto.is_empty() || texto.ends_with('…') {
        return None;
    }
    let (abs, _) = crate::links_ui::caminho_valido(texto, cwd)?;
    if abs.is_dir() {
        return None;
    }
    let linha = if edicao {
        let trecho = trecho_novo(entrada);
        trecho.and_then(|t| std::fs::read_to_string(&abs).ok().and_then(|c| linha_do_trecho(&c, t)))
    } else {
        linha_do_read(entrada)
    };
    Some((abs, edicao, linha.map(|l| (l, 1))))
}

/// Abre o destino: a edição pede o diff (a IDE cai no arquivo se não houver), a leitura abre o arquivo.
pub fn abrir(abs: PathBuf, edicao: bool, pos: Option<(u32, u32)>, cx: &mut gpui::App) {
    if edicao {
        crate::links_ui::abrir_diff(abs, pos, cx);
    } else {
        crate::links_ui::abrir_caminho(abs, pos, cx);
    }
}

/// O arquivo existe (a consulta guardada por 5 s em `links_ui`, a conversa redesenha muito)?
fn e_arquivo(args: &str, cwd: &Path) -> bool {
    let texto = args.trim();
    !texto.is_empty() && !texto.ends_with('…') && crate::links_ui::caminho_valido(texto, cwd).is_some_and(|(abs, _)| crate::links_ui::existe(&abs) == Some(false))
}

/// Os argumentos no cabeçalho da ferramenta: o caminho de um arquivo que existe vira link (sublinhado ao passar o
/// mouse); o clique nele abre na IDE e não abre nem fecha o detalhe. O resto, só o texto.
pub(super) fn args_el(ferramenta: &str, args: &str, entrada: Option<&str>, key: &str, c: &super::CoresTerm, t: &crate::tema::Tema) -> gpui::AnyElement {
    use gpui::{InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled};
    let base = super::mono_nativo(t).min_w_0().truncate().text_color(c.args).child(args.to_string());
    let cwd = super::ctx_links();
    let Some(cwd) = cwd.filter(|d| tipo(ferramenta).is_some() && e_arquivo(args, d)) else { return base.into_any_element() };
    let (f, a, e) = (ferramenta.to_string(), args.to_string(), entrada.map(String::from));
    let dica = if tipo(ferramenta) == Some(true) { tr!("Abrir o diff na IDE (sem diff, o arquivo)") } else { tr!("Abrir o arquivo na IDE") };
    let sel = format!("abrir-arquivo:{key}");
    base.id(SharedString::from(sel.clone()))
        .debug_selector(move || sel.clone())
        .cursor_pointer()
        .hover(|d| d.underline())
        .tooltip(crate::dica::dica(dica))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            if let Some((abs, edicao, pos)) = destino(&f, &a, e.as_deref(), &cwd) {
                abrir(abs, edicao, pos, cx);
            }
        })
        .into_any_element()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn so_as_ferramentas_de_arquivo_abrem() {
        assert_eq!(tipo("Edit"), Some(true));
        assert_eq!(tipo("MultiEdit"), Some(true));
        assert_eq!(tipo("Write"), Some(true));
        assert_eq!(tipo("NotebookEdit"), Some(true));
        assert_eq!(tipo("Read"), Some(false));
        assert_eq!(tipo("Bash"), None);
        assert_eq!(tipo("Grep"), None);
    }

    #[test]
    fn a_linha_do_read_vem_do_offset() {
        assert_eq!(linha_do_read(Some("{\n  \"offset\": 120,\n  \"limit\": 40\n}")), Some(120));
        assert_eq!(linha_do_read(Some("{\"limit\":40,\"offset\":7}")), Some(7));
        assert_eq!(linha_do_read(Some("{\n  \"limit\": 40\n}")), None);
        assert_eq!(linha_do_read(Some("{\"offset\": 0}")), None);
        assert_eq!(linha_do_read(None), None);
    }

    #[test]
    fn o_trecho_novo_e_a_linha_dele() {
        let diff = "- let a = 1;\n+ \n+ let a = 2;\n+ let b = 3;";
        assert_eq!(trecho_novo(Some(diff)), Some("let a = 2;"));
        assert_eq!(trecho_novo(Some("- só apagou")), None);
        assert_eq!(trecho_novo(Some("+ …")), None);
        let arquivo = "fn main() {\n    let a = 2;\n    let b = 3;\n}\n";
        assert_eq!(linha_do_trecho(arquivo, "let a = 2;"), Some(2));
        assert_eq!(linha_do_trecho(arquivo, "  let b = 3;  "), Some(3));
        assert_eq!(linha_do_trecho(arquivo, "não está"), None);
        assert_eq!(linha_do_trecho(arquivo, "  "), None);
    }

    #[test]
    fn o_destino_precisa_de_um_arquivo_que_existe() {
        let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap().to_path_buf();
        let d = raiz.join("target").join("teste").join("abrir-ferramenta").join(std::process::id().to_string());
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("src/a.rs"), "linha um\nlinha dois\nlinha três\n").unwrap();
        // a edição: o arquivo e a linha do trecho novo
        let (abs, edicao, pos) = destino("Edit", "src/a.rs", Some("- linha 2\n+ linha dois"), &d).unwrap();
        assert_eq!((abs.file_name().unwrap().to_str(), edicao, pos), (Some("a.rs"), true, Some((2, 1))));
        // a leitura: a linha do offset
        let (_, edicao, pos) = destino("Read", "src/a.rs", Some("{\n  \"offset\": 3\n}"), &d).unwrap();
        assert_eq!((edicao, pos), (false, Some((3, 1))));
        // sem trecho achado: o arquivo, sem linha
        assert_eq!(destino("Write", "src/a.rs", Some("+ outra coisa"), &d).map(|x| x.2), Some(None));
        // pasta, caminho cortado, arquivo que não existe e outra ferramenta: nada
        assert!(destino("Read", "src", None, &d).is_none());
        assert!(destino("Edit", "src/a.r…", None, &d).is_none());
        assert!(destino("Edit", "src/b.rs", None, &d).is_none());
        assert!(destino("Bash", "src/a.rs", None, &d).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
