//! O editor externo do botão da barra da IDE (Zed, VS Code, Cursor, Windsurf ou um comando livre): qual programa roda e
//! com quais argumentos (a pasta vai no fim). A escolha fica nas Configurações; `ESCRITORIO_EDITOR`, se definida, ganha.
//!
//! No Windows o `code` do PATH é `code.cmd`, que `Command::new("code")` não acha (ele só procura `.exe`): por isso se
//! procura o `.exe` de cada editor onde o instalador o põe e, achando só o `.cmd`, o `.exe` nas pastas de cima dele.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Editor {
    Zed,
    VsCode,
    Cursor,
    Windsurf,
    Outro,
}

impl Editor {
    pub const TODOS: [Editor; 5] = [Editor::Zed, Editor::VsCode, Editor::Cursor, Editor::Windsurf, Editor::Outro];

    /// Como fica gravado nas preferências.
    pub fn chave(self) -> &'static str {
        match self {
            Editor::Zed => "zed",
            Editor::VsCode => "vscode",
            Editor::Cursor => "cursor",
            Editor::Windsurf => "windsurf",
            Editor::Outro => "outro",
        }
    }

    /// Uma chave desconhecida (de uma versão futura, ou estragada) vira o Zed, o de antes.
    pub fn da_chave(s: &str) -> Editor {
        Editor::TODOS.into_iter().find(|e| e.chave() == s).unwrap_or(Editor::Zed)
    }

    /// A escolha das preferências; vazia (o padrão) é a automática: o primeiro editor instalado (visto uma vez só, porque
    /// o botão da IDE pergunta a cada desenho).
    pub fn escolhido(chave: &str) -> Editor {
        if !chave.is_empty() {
            return Editor::da_chave(chave);
        }
        static AUTOMATICO: std::sync::OnceLock<Editor> = std::sync::OnceLock::new();
        *AUTOMATICO.get_or_init(|| automatico(&Sistema::deste_computador()))
    }

    pub fn nome(self) -> &'static str {
        match self {
            Editor::Zed => "Zed",
            Editor::VsCode => "VS Code",
            Editor::Cursor => "Cursor",
            Editor::Windsurf => "Windsurf",
            Editor::Outro => tr!("Outro"),
        }
    }

    /// Windows: (pasta em `Programs` ou em `Program Files`, o `.exe`, o comando do PATH).
    fn no_windows(self) -> Option<(&'static str, &'static str, &'static str)> {
        match self {
            Editor::Zed => Some(("Zed", "Zed.exe", "zed")),
            Editor::VsCode => Some(("Microsoft VS Code", "Code.exe", "code")),
            Editor::Cursor => Some(("cursor", "Cursor.exe", "cursor")),
            Editor::Windsurf => Some(("Windsurf", "Windsurf.exe", "windsurf")),
            Editor::Outro => None,
        }
    }

    /// Linux: os comandos de linha, na ordem (`zeditor` é o nome nos pacotes das distribuições).
    fn no_linux(self) -> &'static [&'static str] {
        match self {
            Editor::Zed => &["zeditor", "zed"],
            Editor::VsCode => &["code"],
            Editor::Cursor => &["cursor"],
            Editor::Windsurf => &["windsurf"],
            Editor::Outro => &[],
        }
    }
}

/// O que o computador tem: as variáveis de ambiente e quais arquivos existem (de mentira nos testes, para rodar a
/// lógica do Windows também no Linux).
pub struct Sistema<'a> {
    pub windows: bool,
    pub var: &'a dyn Fn(&str) -> Option<String>,
    pub existe: &'a dyn Fn(&Path) -> bool,
}

fn var_do_sistema(n: &str) -> Option<String> {
    std::env::var(n).ok()
}

fn arquivo_existe(p: &Path) -> bool {
    p.is_file()
}

impl Sistema<'static> {
    pub fn deste_computador() -> Self {
        Sistema { windows: cfg!(windows), var: &var_do_sistema, existe: &arquivo_existe }
    }
}

/// O programa e os argumentos (falta o alvo, no fim). `achado`: o programa foi visto no disco (senão é só o nome, e o
/// `spawn` provavelmente falha).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comando {
    pub programa: PathBuf,
    pub args: Vec<String>,
    pub achado: bool,
}

/// `ESCRITORIO_EDITOR` (se definida), senão o editor escolhido. `None`: "Outro" sem comando escrito.
pub fn comando(editor: Editor, livre: &str, s: &Sistema) -> Option<Comando> {
    if let Some(v) = da_variavel(s) {
        return da_linha(&v, s);
    }
    if editor == Editor::Outro {
        return da_linha(livre, s);
    }
    let achado = |p: PathBuf| Some(Comando { programa: p, args: Vec::new(), achado: true });
    if s.windows {
        let (pasta, exe, nome) = editor.no_windows()?;
        let instalados: Vec<PathBuf> = [s.valor("LOCALAPPDATA").map(|l| Path::new(&l).join("Programs")), s.valor("ProgramFiles").map(PathBuf::from)]
            .into_iter()
            .flatten()
            .map(|base| base.join(pasta).join(exe))
            .collect();
        let do_path = || resolver_no_windows(nome, &[exe], s);
        // o Zed: o `zed` do PATH (a linha de comando dele) primeiro, como antes; os outros: o .exe instalado
        let primeiro = if editor == Editor::Zed { do_path() } else { None };
        if let Some(p) = primeiro.or_else(|| instalados.into_iter().find(|p| (s.existe)(p))).or_else(do_path) {
            return achado(p);
        }
        return Some(Comando { programa: nome.into(), args: Vec::new(), achado: false });
    }
    let nomes = editor.no_linux();
    if let Some(p) = nomes.iter().find_map(|n| no_path(n, s)) {
        return achado(p);
    }
    Some(Comando { programa: nomes.first()?.into(), args: Vec::new(), achado: false })
}

/// Sem escolha feita: Zed, VS Code, Cursor ou Windsurf, o primeiro que estiver instalado (nenhum: o Zed, como antes).
pub fn automatico(s: &Sistema) -> Editor {
    [Editor::Zed, Editor::VsCode, Editor::Cursor, Editor::Windsurf].into_iter().find(|&e| comando(e, "", s).is_some_and(|c| c.achado)).unwrap_or(Editor::Zed)
}

/// O nome que o botão da barra da IDE mostra.
pub fn rotulo(editor: Editor, livre: &str, s: &Sistema) -> String {
    let linha = match (da_variavel(s), editor) {
        (Some(v), _) => v,
        (None, Editor::Outro) => livre.to_string(),
        (None, e) => return e.nome().into(),
    };
    let Some(prog) = partir(&linha).into_iter().next() else { return "Editor".into() };
    let base = prog.rsplit(['/', '\\']).next().unwrap_or(&prog);
    let base = base.rsplit_once('.').filter(|(_, ext)| ["exe", "cmd", "bat"].contains(&ext.to_lowercase().as_str())).map(|(b, _)| b).unwrap_or(base);
    match base.to_lowercase().as_str() {
        "zed" | "zeditor" => "Zed".into(),
        "code" => "VS Code".into(),
        "cursor" => "Cursor".into(),
        "windsurf" => "Windsurf".into(),
        "" => "Editor".into(),
        _ => base.to_string(),
    }
}

/// O valor de `ESCRITORIO_EDITOR`, se tem algo.
pub fn da_variavel(s: &Sistema) -> Option<String> {
    (s.var)("ESCRITORIO_EDITOR").filter(|v| !v.trim().is_empty())
}

impl Sistema<'_> {
    pub(crate) fn valor(&self, n: &str) -> Option<String> {
        (self.var)(n).filter(|v| !v.is_empty())
    }
}

/// Um comando escrito (o de "Outro" ou o de `ESCRITORIO_EDITOR`): o primeiro pedaço é o programa (um nome solto é
/// procurado no PATH), o resto vai como argumentos.
fn da_linha(linha: &str, s: &Sistema) -> Option<Comando> {
    let mut partes = partir(linha).into_iter();
    let prog = partes.next()?;
    let args: Vec<String> = partes.collect();
    let solto = !prog.contains(['/', '\\']);
    let achado = if !solto {
        let p = PathBuf::from(&prog);
        // um .cmd com caminho: o .exe dele, se estiver por perto
        let p = if s.windows && e_script(&p) { exe_do_script(&p, &[&exe_do_nome(&p)], s).unwrap_or(p) } else { p };
        (s.existe)(&p).then_some(p)
    } else if s.windows {
        resolver_no_windows(&prog, &[&exe_do_nome(Path::new(&prog))], s)
    } else {
        no_path(&prog, s)
    };
    Some(match achado {
        Some(p) => Comando { programa: p, args, achado: true },
        None => Comando { programa: prog.into(), args, achado: false },
    })
}

/// "code" -> "code.exe" (o .exe que se procura perto de um `code.cmd`).
fn exe_do_nome(p: &Path) -> String {
    let base = p.file_stem().map(|b| b.to_string_lossy().to_string()).unwrap_or_default();
    format!("{base}.exe")
}

fn e_script(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
}

/// Windows: o nome no PATH; se for um `.cmd`, o `.exe` do programa nas pastas de cima (o `code.cmd` fica em
/// `Microsoft VS Code\bin`, o `Code.exe` em `Microsoft VS Code`). Sem o `.exe`, fica o `.cmd`: o `Command` da
/// biblioteca padrão roda um `.cmd` dado com caminho pelo `cmd.exe`, com as aspas certas (e o `sem_janela` vale).
fn resolver_no_windows(nome: &str, exes: &[&str], s: &Sistema) -> Option<PathBuf> {
    let p = no_path(nome, s)?;
    if e_script(&p) {
        return Some(exe_do_script(&p, exes, s).unwrap_or(p));
    }
    Some(p)
}

/// O `.exe` até três pastas acima do script (o `cursor.cmd` fica em `cursor\resources\app\bin`).
fn exe_do_script(script: &Path, exes: &[&str], s: &Sistema) -> Option<PathBuf> {
    script.parent()?.ancestors().take(4).find_map(|d| exes.iter().map(|e| d.join(e)).find(|p| (s.existe)(p)))
}

/// O primeiro arquivo `nome` nas pastas do PATH (no Windows, com `.exe`, `.cmd` ou `.bat` se não tiver extensão).
pub(crate) fn no_path(nome: &str, s: &Sistema) -> Option<PathBuf> {
    let path = s.valor("PATH").or_else(|| s.valor("Path"))?;
    let tem_ext = Path::new(nome).extension().is_some();
    let nomes: Vec<String> = if s.windows && !tem_ext { ["exe", "cmd", "bat"].iter().map(|e| format!("{nome}.{e}")).collect() } else { vec![nome.to_string()] };
    path.split(if s.windows { ';' } else { ':' }).map(|d| d.trim().trim_matches('"')).filter(|d| !d.is_empty()).find_map(|d| nomes.iter().map(|n| Path::new(d).join(n)).find(|p| (s.existe)(p)))
}

/// Parte um comando em pedaços: espaços separam, aspas duplas juntam (`"C:\Program Files\x\x.exe" -n`). A barra
/// invertida não escapa nada (é o separador do Windows).
pub fn partir(linha: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut atual = String::new();
    let (mut aspas, mut tem) = (false, false);
    for c in linha.chars() {
        match c {
            '"' => {
                aspas = !aspas;
                tem = true;
            }
            c if c.is_whitespace() && !aspas => {
                if tem {
                    out.push(std::mem::take(&mut atual));
                    tem = false;
                }
            }
            c => {
                atual.push(c);
                tem = true;
            }
        }
    }
    if tem {
        out.push(atual);
    }
    out
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::collections::{HashMap, HashSet};

    /// Um computador de mentira: as variáveis e os arquivos que existem.
    fn com<R>(windows: bool, vars: &[(&str, &str)], arquivos: &[PathBuf], f: impl FnOnce(&Sistema) -> R) -> R {
        let vars: HashMap<String, String> = vars.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let arquivos: HashSet<PathBuf> = arquivos.iter().cloned().collect();
        let var = move |n: &str| vars.get(n).cloned();
        let existe = move |p: &Path| arquivos.contains(p);
        f(&Sistema { windows, var: &var, existe: &existe })
    }

    fn programa(c: Option<Comando>) -> (PathBuf, Vec<String>, bool) {
        let c = c.expect("um comando");
        (c.programa, c.args, c.achado)
    }

    const LOCAL: &str = r"C:\Users\eu\AppData\Local";
    const PF: &str = r"C:\Program Files";

    #[test]
    fn chaves() {
        for e in Editor::TODOS {
            assert_eq!(Editor::da_chave(e.chave()), e);
        }
        assert_eq!(Editor::da_chave("nao-existe"), Editor::Zed);
        assert_eq!(partir(r#" "C:\Program Files\Sublime Text\subl.exe"  -n --wait "#), vec![r"C:\Program Files\Sublime Text\subl.exe", "-n", "--wait"]);
        assert_eq!(partir("  "), Vec::<String>::new());
        assert_eq!(partir(r#"x """#), vec!["x", ""]);
    }

    #[test]
    fn automatico_e_o_primeiro_instalado() {
        let vars = [("LOCALAPPDATA", LOCAL), ("ProgramFiles", PF)];
        let code = Path::new(LOCAL).join("Programs").join("Microsoft VS Code").join("Code.exe");
        let cursor = Path::new(LOCAL).join("Programs").join("cursor").join("Cursor.exe");
        assert_eq!(com(true, &vars, &[cursor.clone(), code], automatico), Editor::VsCode);
        assert_eq!(com(true, &vars, &[cursor], automatico), Editor::Cursor);
        assert_eq!(com(true, &vars, &[], automatico), Editor::Zed);
        assert_eq!(Editor::escolhido("cursor"), Editor::Cursor);
    }

    #[test]
    fn vscode_no_windows() {
        let instalado = Path::new(LOCAL).join("Programs").join("Microsoft VS Code").join("Code.exe");
        let pf = Path::new(PF).join("Microsoft VS Code").join("Code.exe");
        let vars = [("LOCALAPPDATA", LOCAL), ("ProgramFiles", PF)];
        // instalado para o usuário: o Code.exe de lá
        let c = com(true, &vars, std::slice::from_ref(&instalado), |s| comando(Editor::VsCode, "", s));
        assert_eq!(programa(c), (instalado.clone(), vec![], true));
        // instalado para todos
        let c = com(true, &vars, std::slice::from_ref(&pf), |s| comando(Editor::VsCode, "", s));
        assert_eq!(programa(c), (pf, vec![], true));
        // só o code.cmd no PATH (instalado noutro lugar): o Code.exe da pasta de cima
        let outro = Path::new(r"D:\VSCode");
        let (cmd, exe) = (outro.join("bin").join("code.cmd"), outro.join("Code.exe"));
        let path = format!(r"C:\Windows;{}", outro.join("bin").display());
        let vars2 = [("PATH", path.as_str())];
        let c = com(true, &vars2, &[cmd.clone(), exe.clone()], |s| comando(Editor::VsCode, "", s));
        assert_eq!(programa(c), (exe, vec![], true));
        // sem o .exe por perto: o próprio .cmd (a biblioteca padrão o roda pelo cmd.exe)
        let c = com(true, &vars2, std::slice::from_ref(&cmd), |s| comando(Editor::VsCode, "", s));
        assert_eq!(programa(c), (cmd, vec![], true));
        // não instalado: o nome solto, não achado
        let c = com(true, &vars, &[], |s| comando(Editor::VsCode, "", s));
        assert_eq!(programa(c), (PathBuf::from("code"), vec![], false));
    }

    #[test]
    fn zed_cursor_windsurf_no_windows() {
        let vars_base = [("LOCALAPPDATA", LOCAL), ("ProgramFiles", PF)];
        // o Zed: o `zed` do PATH primeiro, senão o Zed.exe instalado
        let zed_bin = Path::new(LOCAL).join("Programs").join("Zed").join("bin");
        let zed_cli = zed_bin.join("zed.exe");
        let zed_app = Path::new(LOCAL).join("Programs").join("Zed").join("Zed.exe");
        let path = zed_bin.display().to_string();
        let vars = [("LOCALAPPDATA", LOCAL), ("PATH", path.as_str())];
        assert_eq!(programa(com(true, &vars, &[zed_cli.clone(), zed_app.clone()], |s| comando(Editor::Zed, "", s))).0, zed_cli);
        assert_eq!(programa(com(true, &vars_base, std::slice::from_ref(&zed_app), |s| comando(Editor::Zed, "", s))).0, zed_app);
        assert_eq!(programa(com(true, &vars_base, &[], |s| comando(Editor::Zed, "", s))), (PathBuf::from("zed"), vec![], false));
        // o Cursor: o .exe instalado; só o cursor.cmd no PATH, o Cursor.exe três pastas acima
        let cursor = Path::new(LOCAL).join("Programs").join("cursor");
        assert_eq!(programa(com(true, &vars_base, &[cursor.join("Cursor.exe")], |s| comando(Editor::Cursor, "", s))).0, cursor.join("Cursor.exe"));
        let cbin = Path::new(r"E:\cursor").join("resources").join("app").join("bin");
        let p = cbin.display().to_string();
        let achado = programa(com(true, &[("PATH", p.as_str())], &[cbin.join("cursor.cmd"), Path::new(r"E:\cursor").join("Cursor.exe")], |s| comando(Editor::Cursor, "", s)));
        assert_eq!(achado.0, Path::new(r"E:\cursor").join("Cursor.exe"));
        let ws = Path::new(LOCAL).join("Programs").join("Windsurf").join("Windsurf.exe");
        assert_eq!(programa(com(true, &vars_base, std::slice::from_ref(&ws), |s| comando(Editor::Windsurf, "", s))).0, ws);
    }

    #[test]
    fn no_linux() {
        let vars = [("PATH", "/usr/local/bin:/usr/bin")];
        assert_eq!(programa(com(false, &vars, &[PathBuf::from("/usr/bin/zeditor")], |s| comando(Editor::Zed, "", s))).0, PathBuf::from("/usr/bin/zeditor"));
        assert_eq!(programa(com(false, &vars, &[PathBuf::from("/usr/local/bin/zed")], |s| comando(Editor::Zed, "", s))).0, PathBuf::from("/usr/local/bin/zed"));
        assert_eq!(programa(com(false, &vars, &[], |s| comando(Editor::Zed, "", s))), (PathBuf::from("zeditor"), vec![], false));
        assert_eq!(programa(com(false, &vars, &[PathBuf::from("/usr/bin/code")], |s| comando(Editor::VsCode, "", s))), (PathBuf::from("/usr/bin/code"), vec![], true));
        assert_eq!(programa(com(false, &vars, &[], |s| comando(Editor::Cursor, "", s))), (PathBuf::from("cursor"), vec![], false));
    }

    #[test]
    fn outro_e_variavel() {
        // "Outro" sem comando: nada
        assert_eq!(com(false, &[], &[], |s| comando(Editor::Outro, "  ", s)), None);
        // com argumentos; o nome solto vai pelo PATH
        let c = com(false, &[("PATH", "/usr/bin")], &[PathBuf::from("/usr/bin/subl")], |s| comando(Editor::Outro, "subl -n", s));
        assert_eq!(programa(c), (PathBuf::from("/usr/bin/subl"), vec!["-n".into()], true));
        // no Windows, um caminho com espaço entre aspas
        let subl = PathBuf::from(r"C:\Program Files\Sublime Text\subl.exe");
        let c = com(true, &[], std::slice::from_ref(&subl), |s| comando(Editor::Outro, r#""C:\Program Files\Sublime Text\subl.exe" -n"#, s));
        assert_eq!(programa(c), (subl, vec!["-n".into()], true));
        // `code` escrito à mão no Windows: o Code.exe ao lado do code.cmd
        // (as pastas montadas com `join`, para a de cima ser a pasta de cima também no Linux)
        let raiz = Path::new(r"D:\VSCode");
        let bin = raiz.join("bin");
        let p = bin.display().to_string();
        let c = com(true, &[("PATH", p.as_str())], &[bin.join("code.cmd"), raiz.join("code.exe")], |s| comando(Editor::Outro, "code --new-window", s));
        assert_eq!(programa(c), (raiz.join("code.exe"), vec!["--new-window".into()], true));
        // ESCRITORIO_EDITOR ganha da escolha
        let vars = [("ESCRITORIO_EDITOR", "nvim-qt"), ("PATH", "/usr/bin")];
        let c = com(false, &vars, &[PathBuf::from("/usr/bin/code")], |s| comando(Editor::VsCode, "", s));
        assert_eq!(programa(c), (PathBuf::from("nvim-qt"), vec![], false));
        assert_eq!(com(false, &vars, &[], |s| rotulo(Editor::VsCode, "", s)), "nvim-qt");
        // vazia não conta
        assert_eq!(com(false, &[("ESCRITORIO_EDITOR", " ")], &[], |s| rotulo(Editor::Cursor, "", s)), "Cursor");
    }

    #[test]
    fn rotulos() {
        com(true, &[], &[], |s| {
            assert_eq!(rotulo(Editor::VsCode, "", s), "VS Code");
            assert_eq!(rotulo(Editor::Outro, "", s), "Editor");
            assert_eq!(rotulo(Editor::Outro, r#""C:\Program Files\Sublime Text\subl.exe" -n"#, s), "subl");
            assert_eq!(rotulo(Editor::Outro, r"C:\x\Code.exe", s), "VS Code");
            assert_eq!(rotulo(Editor::Outro, "zeditor", s), "Zed");
        });
    }
}
