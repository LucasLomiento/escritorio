//! Os prompts já digitados num projeto, do `history.jsonl` de cada conta do Claude Code: é o histórico que o ↑ do CLI
//! percorre. Cada linha é `{"display", "pastedContents", "timestamp", "project", "sessionId"}`; o texto colado aparece no
//! `display` como `[Pasted text #1 +20 lines]`, com o conteúdo em `pastedContents`. Só leitura: `~/.claude*` nunca é
//! escrito.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::modelo::salas::normalize_cwd;
use crate::tipos::Ms;

/// O arquivo dentro da pasta da conta.
pub const ARQUIVO: &str = "history.jsonl";
/// Quanto do fim de cada `history.jsonl` é lido (o arquivo só cresce; o que importa é o recente).
const CAUDA_BYTES: u64 = 4 * 1024 * 1024;
/// Quantos prompts do projeto entram (o CLI guarda 100 para o ↑).
pub const MAX_DO_PROJETO: usize = 100;

static COLADO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[(?:Pasted text|\.\.\.Truncated text) #(\d+)(?: \+\d+ lines)?(?:\.\.\.)?\]").expect("regex"));
static IMAGEM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r" ?\[Image #\d+\]").expect("regex"));

/// Um prompt do `history.jsonl`.
#[derive(Clone, Debug, PartialEq)]
pub struct PromptDoHistorico {
    pub texto: String,
    pub at: Ms,
    /// A sessão do Claude Code em que ele foi digitado (as linhas antigas não têm).
    pub sessao: Option<String>,
}

/// Sem as imagens coladas: as marcas `[Image #1]` e o `[imagem]` que a conversa põe no lugar delas (a imagem não volta,
/// só o texto, como no CLI).
pub fn sem_imagens(texto: &str) -> String {
    let mut t = IMAGEM.replace_all(texto, "").into_owned();
    for marca in ["[imagem]", tr!("[imagem]")] {
        t = t.replace(&format!(" {marca}"), "").replace(marca, "");
    }
    let linhas: Vec<&str> = t.split('\n').map(str::trim_end).collect();
    linhas.join("\n").trim().to_string()
}

/// O texto de uma linha do `history.jsonl` se ela é do projeto (com o texto colado de volta no lugar da marca).
pub fn de_linha(linha: &str, projeto: &str) -> Option<PromptDoHistorico> {
    let v: Value = serde_json::from_str(linha).ok()?;
    let p = v.get("project")?.as_str()?;
    if normalize_cwd(p) != projeto {
        return None;
    }
    let display = v.get("display")?.as_str()?;
    let colados = v.get("pastedContents").and_then(Value::as_object);
    let texto = COLADO.replace_all(display, |m: &regex::Captures| {
        let conteudo = colados.and_then(|c| c.get(&m[1])).filter(|c| c.get("type").and_then(Value::as_str) == Some("text")).and_then(|c| c.get("content")?.as_str());
        conteudo.map(String::from).unwrap_or_else(|| m[0].to_string())
    });
    let texto = sem_imagens(&texto);
    if texto.is_empty() {
        return None;
    }
    let at = v.get("timestamp").and_then(Value::as_i64).unwrap_or(0);
    let sessao = v.get("sessionId").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from);
    Some(PromptDoHistorico { texto, at, sessao })
}

/// O fim do arquivo (sem a primeira linha, que pode ter vindo pela metade).
fn cauda(caminho: &Path) -> Option<String> {
    let mut f = std::fs::File::open(caminho).ok()?;
    let tamanho = f.metadata().ok()?.len();
    let inicio = tamanho.saturating_sub(CAUDA_BYTES);
    f.seek(SeekFrom::Start(inicio)).ok()?;
    let mut bytes = Vec::with_capacity((tamanho - inicio) as usize);
    f.take(CAUDA_BYTES).read_to_end(&mut bytes).ok()?;
    let texto = String::from_utf8_lossy(&bytes).into_owned();
    if inicio > 0 {
        return texto.split_once('\n').map(|(_, resto)| resto.to_string());
    }
    Some(texto)
}

/// Os prompts digitados na pasta `projeto`, dos `history.jsonl` das contas (`pastas`), do mais antigo ao mais novo; no
/// máximo [`MAX_DO_PROJETO`].
pub fn do_projeto(pastas: &[PathBuf], projeto: &str) -> Vec<PromptDoHistorico> {
    let projeto = normalize_cwd(projeto);
    if projeto.is_empty() {
        return Vec::new();
    }
    // só as linhas com o nome da pasta passam pelo JSON (o arquivo tem todos os projetos)
    let nome = crate::js::basename(&projeto);
    let pista = Some(nome).filter(|n| !n.is_empty() && !n.contains(['"', '\\']));
    let mut todos: Vec<PromptDoHistorico> = Vec::new();
    for pasta in pastas {
        let Some(texto) = cauda(&pasta.join(ARQUIVO)) else { continue };
        let linhas = texto.lines().filter(|l| pista.is_none_or(|p| l.contains(p)));
        todos.extend(linhas.filter_map(|l| de_linha(l, &projeto)));
    }
    // estável: com várias contas, as linhas de cada uma ficam na ordem em que foram escritas
    todos.sort_by_key(|p| p.at);
    let sobra = todos.len().saturating_sub(MAX_DO_PROJETO);
    todos.drain(..sobra);
    todos
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pasta(nome: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("escritorio-rs-prompts-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn linha(display: &str, at: Ms, projeto: &str, sessao: &str) -> String {
        serde_json::json!({ "display": display, "pastedContents": {}, "timestamp": at, "project": projeto, "sessionId": sessao }).to_string()
    }

    #[test]
    fn so_os_do_projeto_na_ordem_e_com_o_texto_colado() {
        let (a, b) = (pasta("a"), pasta("b"));
        let proj = if cfg!(windows) { r"C:\x\proj" } else { "/x/proj" };
        let outro = if cfg!(windows) { r"C:\x\outro" } else { "/x/outro" };
        let colado = serde_json::json!({
            "display": "veja [Pasted text #1 +2 lines] e [Image #2]", "timestamp": 5, "project": proj,
            "pastedContents": { "1": { "id": 1, "type": "text", "content": "linha 1\nlinha 2\nlinha 3" } }
        });
        let conta_a = [linha("primeiro", 1, proj, "s1"), linha("de outro projeto", 2, outro, "s1"), "não é json".into(), colado.to_string()].join("\n");
        std::fs::write(a.join(ARQUIVO), conta_a + "\n").unwrap();
        // a outra conta, com a pasta escrita de outro jeito (barra no fim)
        let proj_b = format!("{proj}{}", if cfg!(windows) { r"\" } else { "/" });
        std::fs::write(b.join(ARQUIVO), [linha("segundo", 3, &proj_b, "s2"), linha("[Image #1]", 4, proj, "s2")].join("\n")).unwrap();
        let v = do_projeto(&[a.clone(), b.clone(), pasta("sem-arquivo")], proj);
        let textos: Vec<&str> = v.iter().map(|p| p.texto.as_str()).collect();
        assert_eq!(textos, ["primeiro", "segundo", "veja linha 1\nlinha 2\nlinha 3 e"]);
        assert_eq!(v[0].sessao.as_deref(), Some("s1"));
        assert!(do_projeto(std::slice::from_ref(&a), "").is_empty());
        let _ = std::fs::remove_dir_all(a);
        let _ = std::fs::remove_dir_all(b);
    }

    #[test]
    fn no_maximo_cem_os_mais_novos() {
        let d = pasta("cem");
        let linhas: Vec<String> = (0..150).map(|i| linha(&format!("p{i}"), i, "/y", "s")).collect();
        std::fs::write(d.join(ARQUIVO), linhas.join("\n")).unwrap();
        let v = do_projeto(std::slice::from_ref(&d), "/y");
        assert_eq!(v.len(), MAX_DO_PROJETO);
        assert_eq!(v.first().unwrap().texto, "p50");
        assert_eq!(v.last().unwrap().texto, "p149");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn imagens_somem_e_o_texto_fica() {
        assert_eq!(sem_imagens("olha isto [Image #1]\n[imagem]"), "olha isto");
        assert_eq!(sem_imagens("[Image #1] [Image #2]"), "");
        // o recuo do texto fica
        assert_eq!(sem_imagens("[Image #1] a\n    b"), "a\n    b");
    }
}
