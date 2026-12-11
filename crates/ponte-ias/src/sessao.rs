//! Sessões de outras IAs no terminal do app: em vez do Claude Code, o programa interativo da própria IA, na pasta do
//! projeto, como se a pessoa o abrisse num terminal (a IA edita e roda comandos com as aprovações dela, e entra com a
//! conta dela). O app abre pelo guardião das sessões (`sessoes`), com os argumentos numa lista (sem shell), e encerra
//! pelo PID.
//!
//! - ChatGPT: o Codex CLI (`codex`, sem argumentos);
//! - Gemini: o Antigravity CLI (`agy`, sem argumentos; procurado também onde o instalador o deixa);
//! - Nemotron: o Codex CLI com o provedor da NVIDIA (`-c model_providers.nvidia.*`, ver [`NVIDIA`]) e o modelo das
//!   Configurações (`-m`); a chave fica na variável [`ajustes::VAR_CHAVE_NVIDIA`], que só o Codex lê.
//!
//! - as IAs que a pessoa cadastrar (Suas IAs): o Codex CLI com o provedor de cada uma (um [`ProvedorDoCodex`]) e o
//!   modelo do cadastro.
//!
//! O ChatGPT e o Gemini abrem com o modelo escolhido nas Configurações (`-m` do Codex, `--model` do `agy`), se houver. Nunca vão opções que pulam as aprovações (o
//! gerente das sessões recusa).
//!
//! O app só confere se a variável da chave existe; o valor não é lido nem guardado.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use crate::ajustes::{self, Ajustes, Ia, IaPropria};
use crate::executor;

/// O programa de uma sessão: o executável (que roda direto, sem shell), os argumentos e as variáveis a mais.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessaoInterativa {
    pub programa: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// Um provedor do Codex CLI pelo Responses API (`-c model_provider=<id>` e `-c model_providers.<id>.*`, só desta
/// sessão: nada vai para o `~/.codex/config.toml`). `extras`: outras opções `-c` que valem com ele.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProvedorDoCodex<'a> {
    pub id: &'a str,
    pub nome: &'a str,
    pub base_url: &'a str,
    /// A variável de ambiente com a chave (o Codex lê; o app só confere se existe).
    pub env_key: &'a str,
    pub wire_api: &'a str,
    pub extras: &'a [(&'a str, &'a str)],
}

/// O provedor da NVIDIA (o Nemotron): o mesmo de [`ajustes::PROVEDOR_NVIDIA`], na forma de um provedor qualquer.
pub const NVIDIA: ProvedorDoCodex<'static> = ProvedorDoCodex {
    id: "nvidia",
    nome: "NVIDIA",
    base_url: "https://integrate.api.nvidia.com/v1",
    env_key: ajustes::VAR_CHAVE_NVIDIA,
    wire_api: "responses",
    extras: &[("web_search", "disabled")],
};

/// A cor de cada IA (a camisa do boneco no escritório, "o outro time"): o verde do ChatGPT, o azul do Gemini, o
/// verde-amarelado da NVIDIA e, nas cadastradas, um roxo.
pub fn cor(ia: Ia) -> &'static str {
    match ia {
        Ia::Chatgpt => "#10a37f",
        Ia::Gemini => "#4285f4",
        Ia::Nemotron => "#76b900",
        Ia::Propria(_) => "#8e6bd8",
    }
}

/// O provedor do Codex de uma IA cadastrada (`nome`: o [`IaPropria::nome_do_codex`], que quem chama guarda).
pub fn provedor_da_propria<'a>(p: &'a IaPropria, nome: &'a str) -> ProvedorDoCodex<'a> {
    ProvedorDoCodex { id: p.id.as_str(), nome, base_url: p.url.trim(), env_key: p.variavel.trim(), wire_api: "responses", extras: &[("web_search", "disabled")] }
}

/// As opções `-c` de um provedor do Codex, cada opção e cada valor num argumento.
pub fn args_de_provedor(p: &ProvedorDoCodex) -> Vec<String> {
    let mut pares: Vec<(String, &str)> = vec![
        ("model_provider".into(), p.id),
        (format!("model_providers.{}.name", p.id), p.nome),
        (format!("model_providers.{}.base_url", p.id), p.base_url),
        (format!("model_providers.{}.env_key", p.id), p.env_key),
        (format!("model_providers.{}.wire_api", p.id), p.wire_api),
    ];
    pares.extend(p.extras.iter().map(|(k, v)| (k.to_string(), *v)));
    pares.into_iter().flat_map(|(k, v)| ["-c".to_string(), executor::config_do_codex(&k, v)]).collect()
}

/// OS ARGUMENTOS DO MODELO DA SESSÃO: o único lugar onde eles são montados, com o modelo das Configurações. O Nemotron
/// sempre tem um (`-m`; inválido, o padrão); o ChatGPT (`-m`, do Codex) e o Gemini (`--model`, do `agy`) só se a
/// pessoa escolheu um válido (senão, o padrão do programa); a cadastrada, o do cadastro (`-m`).
pub fn args_do_modelo(ia: Ia, a: &Ajustes) -> Vec<String> {
    let valido = |m: &str| Some(m.trim().to_string()).filter(|m| ajustes::modelo_valido(m));
    let (opcao, modelo) = match ia {
        Ia::Nemotron => ("-m", valido(a.modelo_nemotron()).or_else(|| Some(ajustes::MODELO_NEMOTRON_PADRAO.to_string()))),
        Ia::Chatgpt => ("-m", a.modelo_chatgpt().and_then(valido)),
        Ia::Gemini => ("--model", a.modelo_gemini().and_then(valido)),
        Ia::Propria(_) => ("-m", a.propria(ia).and_then(|p| valido(&p.modelo))),
    };
    modelo.map(|m| vec![opcao.to_string(), m]).unwrap_or_default()
}

/// O Codex CLI que roda direto: um `.exe` (ou, fora do Windows, o arquivo achado); o `codex.cmd` do npm vira o
/// `codex.exe` do pacote, com as variáveis que o `codex.js` passaria. Sem um que rode direto: `None`.
pub fn codex(path: Option<&OsStr>) -> Option<SessaoInterativa> {
    let achado = ajustes::procurar(ajustes::Cli::Codex.programa(), path)?;
    if let Some((exe, raiz)) = executor::codex_nativo(&achado) {
        let env = vec![("CODEX_MANAGED_PACKAGE_ROOT".to_string(), raiz.to_string_lossy().into_owned()), ("CODEX_MANAGED_BY_NPM".to_string(), "1".to_string())];
        return Some(SessaoInterativa { programa: exe, args: Vec::new(), env });
    }
    roda_direto(&achado).then(|| SessaoInterativa { programa: achado, args: Vec::new(), env: Vec::new() })
}

/// O Antigravity CLI (`agy`) que roda direto (no Windows, o `.exe`).
pub fn agy(path: Option<&OsStr>) -> Option<SessaoInterativa> {
    let achado = ajustes::procurar(ajustes::Cli::Antigravity.programa(), path)?;
    roda_direto(&achado).then(|| SessaoInterativa { programa: achado, args: Vec::new(), env: Vec::new() })
}

/// No Windows, só o `.exe` (ou `.com`) abre sem o `cmd.exe`; nos outros sistemas, o que o PATH achou.
fn roda_direto(p: &Path) -> bool {
    !cfg!(windows) || p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("com"))
}

/// O Codex CLI com um provedor (e o modelo, nos `args_do_modelo`), se o Codex está instalado e a chave do provedor
/// existe no ambiente (`tem_var`: só a presença).
pub fn codex_com_provedor(path: Option<&OsStr>, p: &ProvedorDoCodex, tem_var: &dyn Fn(&str) -> bool, modelo: Vec<String>) -> Option<SessaoInterativa> {
    if !tem_var(p.env_key) {
        return None;
    }
    let mut s = codex(path)?;
    s.args.extend(args_de_provedor(p));
    s.args.extend(modelo);
    Some(s)
}

/// O programa da sessão de uma IA, pronto para abrir na pasta (o guardião abre na pasta do projeto; o Codex e o `agy`
/// trabalham na pasta em que abrem). `path`: onde procurar (o PATH do app e as pastas dos instaladores, ver
/// [`path_de_busca`]); `tem_var`: a variável existe e não está vazia (o Nemotron e as cadastradas precisam da chave);
/// `a`: os ajustes das outras IAs (os modelos e as cadastradas; uma cadastrada com o cadastro errado não abre).
pub fn montar(ia: Ia, a: &Ajustes, path: Option<&OsStr>, tem_var: &dyn Fn(&str) -> bool) -> Option<SessaoInterativa> {
    let modelo = args_do_modelo(ia, a);
    let mut s = match ia {
        Ia::Chatgpt => codex(path)?,
        Ia::Gemini => agy(path)?,
        Ia::Nemotron => return codex_com_provedor(path, &NVIDIA, tem_var, modelo),
        Ia::Propria(_) => {
            let p = a.propria(ia).filter(|p| p.conferir().is_ok())?;
            let nome = p.nome_do_codex();
            return codex_com_provedor(path, &provedor_da_propria(p, &nome), tem_var, modelo);
        }
    };
    s.args.extend(modelo);
    Some(s)
}

/// As IAs que dá para abrir numa sessão agora (na ordem de [`Ajustes::todas`]: as três do app e as cadastradas).
pub fn prontas(a: &Ajustes, path: Option<&OsStr>, tem_var: &dyn Fn(&str) -> bool) -> Vec<Ia> {
    a.todas().into_iter().filter(|ia| montar(*ia, a, path, tem_var).is_some()).collect()
}

/// A variável existe e não está vazia neste processo (só a presença: o valor não sai daqui).
pub fn tem_var_no_processo(nome: &str) -> bool {
    std::env::var_os(nome).is_some_and(|v| !v.is_empty())
}

/// Onde procurar os programas: o `path` e, no fim, as pastas dos instaladores ([`ajustes::pastas_padrao_com`]) e, no
/// Windows, a pasta global do npm (`%APPDATA%\npm`), com as variáveis de `var`.
pub fn path_de_busca(path: Option<&OsStr>, var: &dyn Fn(&str) -> Option<OsString>) -> Option<OsString> {
    let mut extras = ajustes::pastas_padrao_com(var);
    if cfg!(windows)
        && let Some(npm) = var("APPDATA").filter(|v| !v.is_empty()).map(|a| PathBuf::from(a).join("npm"))
    {
        extras.push(npm);
    }
    ajustes::path_com(path, extras)
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::collections::HashMap;

    fn criar(p: &Path) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    fn exe(nome: &str) -> String {
        if cfg!(windows) { format!("{nome}.exe") } else { nome.to_string() }
    }

    /// As variáveis de mentira do teste (nenhuma do processo): a chave da NVIDIA só aqui, com um valor qualquer.
    fn vars(pares: &[(&str, &str)]) -> impl Fn(&str) -> bool {
        let m: HashMap<String, String> = pares.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        move |k: &str| m.get(k).is_some_and(|v| !v.is_empty())
    }

    #[test]
    fn so_as_prontas_aparecem() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let path = std::env::join_paths([&bin]).unwrap();
        let sem_chave = vars(&[]);
        let com_chave = vars(&[("NVIDIA_API_KEY", "chave-de-teste")]);
        assert!(prontas(&Ajustes::default(), Some(&path), &com_chave).is_empty());
        criar(&bin.join(exe("codex")));
        assert_eq!(prontas(&Ajustes::default(), Some(&path), &sem_chave), [Ia::Chatgpt]);
        assert_eq!(prontas(&Ajustes::default(), Some(&path), &vars(&[("NVIDIA_API_KEY", "")])), [Ia::Chatgpt]);
        assert_eq!(prontas(&Ajustes::default(), Some(&path), &com_chave), [Ia::Chatgpt, Ia::Nemotron]);
        criar(&bin.join(exe("agy")));
        assert_eq!(prontas(&Ajustes::default(), Some(&path), &com_chave), Ia::TODAS);
        // o Gemini CLI sozinho não abre a sessão do Gemini (só o agy)
        std::fs::remove_file(bin.join(exe("agy"))).unwrap();
        criar(&bin.join(exe("gemini")));
        assert_eq!(prontas(&Ajustes::default(), Some(&path), &sem_chave), [Ia::Chatgpt]);
    }

    #[test]
    fn o_agy_tambem_e_achado_onde_o_instalador_deixa() {
        let tmp = tempfile::tempdir().unwrap();
        let (local, casa) = (tmp.path().join("local"), tmp.path().join("casa"));
        let onde = if cfg!(windows) { local.join("agy").join("bin") } else { casa.join(".local").join("bin") };
        criar(&onde.join(exe("agy")));
        let var = |k: &str| match k {
            "LOCALAPPDATA" => Some(local.clone().into_os_string()),
            "HOME" => Some(casa.clone().into_os_string()),
            _ => None,
        };
        let vazio = std::env::join_paths([tmp.path().join("nada")]).unwrap();
        assert_eq!(prontas(&Ajustes::default(), Some(&vazio), &vars(&[])), Vec::<Ia>::new());
        let path = path_de_busca(Some(&vazio), &var);
        let s = montar(Ia::Gemini, &Ajustes::default(), path.as_deref(), &vars(&[])).unwrap();
        assert_eq!(s, SessaoInterativa { programa: onde.join(exe("agy")), args: vec![], env: vec![] });
    }

    #[test]
    fn os_argumentos_de_cada_ia() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("bin");
        criar(&bin.join(exe("codex")));
        criar(&bin.join(exe("agy")));
        let path = std::env::join_paths([&bin]).unwrap();
        let chave = vars(&[("NVIDIA_API_KEY", "chave-de-teste")]);
        let mut a = Ajustes { modelo_nemotron: "nvidia/x".into(), ..Ajustes::default() };
        let chatgpt = montar(Ia::Chatgpt, &a, Some(&path), &chave).unwrap();
        assert_eq!(chatgpt, SessaoInterativa { programa: bin.join(exe("codex")), args: vec![], env: vec![] });
        let gemini = montar(Ia::Gemini, &a, Some(&path), &chave).unwrap();
        assert_eq!(gemini, SessaoInterativa { programa: bin.join(exe("agy")), args: vec![], env: vec![] });
        a.modelo_nemotron = "nvidia/nemotron-3-ultra-550b-a55b".into();
        let nemotron = montar(Ia::Nemotron, &a, Some(&path), &chave).unwrap();
        let esperado: Vec<String> = [
            "-c",
            "model_provider=nvidia",
            "-c",
            "model_providers.nvidia.name=NVIDIA",
            "-c",
            "model_providers.nvidia.base_url=https://integrate.api.nvidia.com/v1",
            "-c",
            "model_providers.nvidia.env_key=NVIDIA_API_KEY",
            "-c",
            "model_providers.nvidia.wire_api=responses",
            "-c",
            "web_search=disabled",
            "-m",
            "nvidia/nemotron-3-ultra-550b-a55b",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(nemotron.args, esperado);
        assert_eq!(nemotron.programa, bin.join(exe("codex")));
        // o mesmo que as chamadas do servidor passam (`executor::args_da_nvidia`)
        assert_eq!(nemotron.args, executor::args_do_provedor(&executor::Api::nvidia().provedor(), "nvidia/nemotron-3-ultra-550b-a55b"));
        // modelo vazio ou inválido: o padrão
        a.modelo_nemotron = "x y".into();
        let padrao = montar(Ia::Nemotron, &a, Some(&path), &chave).unwrap();
        assert_eq!(padrao.args.last().map(String::as_str), Some(ajustes::MODELO_NEMOTRON_PADRAO));
        // nada que pule as aprovações
        for s in [&chatgpt, &gemini, &nemotron] {
            assert!(s.args.iter().all(|a| !a.contains("dangerously") && !a.contains("yolo") && !a.contains("never") && !a.contains("bypass")), "{:?}", s.args);
        }
        // o modelo escolhido do ChatGPT (-m) e do Gemini (--model); inválido, o padrão do programa
        a.modelo_chatgpt = "gpt-6.2-sol".into();
        a.modelo_gemini = "gemini-4-hydrogen-high".into();
        assert_eq!(montar(Ia::Chatgpt, &a, Some(&path), &chave).unwrap().args, ["-m", "gpt-6.2-sol"]);
        assert_eq!(montar(Ia::Gemini, &a, Some(&path), &chave).unwrap().args, ["--model", "gemini-4-hydrogen-high"]);
        a.modelo_chatgpt = "x; y".into();
        assert!(montar(Ia::Chatgpt, &a, Some(&path), &chave).unwrap().args.is_empty());
    }

    #[test]
    fn uma_ia_cadastrada_abre_pelo_codex_com_o_provedor_dela() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("bin");
        criar(&bin.join(exe("codex")));
        let path = std::env::join_paths([&bin]).unwrap();
        let p = IaPropria {
            id: "minha".into(),
            nome: "Minha IA".into(),
            url: "https://exemplo.invalid/v1".into(),
            variavel: "MINHA_CHAVE".into(),
            modelo: "m1".into(),
            ..IaPropria::default()
        };
        let ia = p.ia().unwrap();
        let mut a = Ajustes { proprias: vec![p], ..Ajustes::default() };
        let com_chave = vars(&[("MINHA_CHAVE", "x")]);
        assert_eq!(prontas(&a, Some(&path), &vars(&[])), [Ia::Chatgpt]);
        assert_eq!(prontas(&a, Some(&path), &com_chave), [Ia::Chatgpt, ia]);
        let s = montar(ia, &a, Some(&path), &com_chave).unwrap();
        assert_eq!(
            s.args,
            ["-c", "model_provider=minha", "-c", "model_providers.minha.name=Minha-IA", "-c", "model_providers.minha.base_url=https://exemplo.invalid/v1", "-c", "model_providers.minha.env_key=MINHA_CHAVE", "-c", "model_providers.minha.wire_api=responses", "-c", "web_search=disabled", "-m", "m1"]
                .map(String::from)
                .to_vec()
        );
        // o mesmo que as chamadas do servidor passam
        assert_eq!(s.args, executor::args_do_provedor(&executor::Api::da_propria(&a.proprias[0], "Minha IA").provedor(), "m1"));
        assert_eq!(cor(ia), "#8e6bd8");
        // um cadastro que não vale não abre
        a.proprias[0].url = "http://exemplo.invalid/v1".into();
        assert!(montar(ia, &a, Some(&path), &com_chave).is_none());
    }

    #[test]
    fn um_provedor_qualquer_pelo_codex() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("bin");
        criar(&bin.join(exe("codex")));
        let path = std::env::join_paths([&bin]).unwrap();
        let p = ProvedorDoCodex { id: "minha", nome: "Minha IA", base_url: "https://exemplo.invalid/v1", env_key: "MINHA_CHAVE", wire_api: "responses", extras: &[] };
        assert!(codex_com_provedor(Some(&path), &p, &vars(&[]), vec![]).is_none());
        let s = codex_com_provedor(Some(&path), &p, &vars(&[("MINHA_CHAVE", "x")]), vec!["-m".into(), "m1".into()]).unwrap();
        assert_eq!(
            s.args,
            ["-c", "model_provider=minha", "-c", "model_providers.minha.name=\"Minha IA\"", "-c", "model_providers.minha.base_url=https://exemplo.invalid/v1", "-c", "model_providers.minha.env_key=MINHA_CHAVE", "-c", "model_providers.minha.wire_api=responses", "-m", "m1"]
                .map(String::from)
                .to_vec()
        );
    }

    #[test]
    fn o_codex_do_npm_vira_o_exe_do_pacote() {
        if !cfg!(windows) {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let npm = tmp.path().join("npm");
        criar(&npm.join("codex.cmd"));
        let path = std::env::join_paths([&npm]).unwrap();
        // sem o .exe do pacote, o .cmd não abre direto: não está pronta
        assert!(codex(Some(&path)).is_none());
        let raiz = npm.join("node_modules").join("@openai").join("codex");
        let alvo = if cfg!(target_arch = "aarch64") { ("codex-win32-arm64", "aarch64-pc-windows-msvc") } else { ("codex-win32-x64", "x86_64-pc-windows-msvc") };
        let exe = raiz.join("node_modules").join("@openai").join(alvo.0).join("vendor").join(alvo.1).join("bin").join("codex.exe");
        criar(&exe);
        let s = codex(Some(&path)).unwrap();
        assert_eq!(s.programa, exe);
        assert_eq!(s.env, vec![("CODEX_MANAGED_PACKAGE_ROOT".to_string(), raiz.to_string_lossy().into_owned()), ("CODEX_MANAGED_BY_NPM".to_string(), "1".to_string())]);
        // um agy.cmd também não abre direto
        criar(&npm.join("agy.cmd"));
        assert!(agy(Some(&path)).is_none());
    }
}
