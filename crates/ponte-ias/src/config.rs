//! O que o app passa ao Claude Code ao abrir uma sessão: `--mcp-config=<dados>/outras-ias/mcp.json` (o servidor
//! `bullpen`, com os ajustes no `env`) e `--append-system-prompt` com o guia. Sem nenhuma IA ligada e instalada e sem as
//! ferramentas de imagem locais (ou sem o programa do servidor), nenhum argumento: o Claude Code abre exatamente como sem esta função. Nada vai para o
//! `~/.claude` nem para o projeto; o `--strict-mcp-config` fica de fora (os servidores MCP da pessoa continuam).

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::json;

use crate::roteamento::{self, Situacao};
use crate::{Ajustes, Ia, Modo, guia};

/// O arquivo do `--mcp-config`.
pub fn arquivo(dados: &Path) -> PathBuf {
    dados.join("mcp.json")
}

/// Grava o arquivo do `--mcp-config` (de uma vez: outra janela do app pode estar abrindo uma sessão).
pub fn escrever(ajustes: &Ajustes, servidor: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(&ajustes.dados)?;
    let conteudo = json!({
        "mcpServers": {
            crate::SERVIDOR: {
                "type": "stdio",
                "command": servidor,
                "args": [],
                "env": {crate::VAR_AJUSTES: serde_json::to_string(ajustes).map_err(io::Error::other)?}
            }
        }
    });
    let arq = arquivo(&ajustes.dados);
    let tmp = ajustes.dados.join(format!("mcp.json.{}.tmp", std::process::id()));
    fs::write(&tmp, serde_json::to_vec_pretty(&conteudo).map_err(io::Error::other)?)?;
    fs::rename(&tmp, &arq).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })?;
    Ok(arq)
}

/// No Windows, um executável em uso não pode ser trocado: se o Claude Code rodasse o servidor de dentro da pasta do
/// app, atualizar o app com uma sessão aberta falharia. Ele roda de uma cópia na pasta de dados, uma por versão (o nome
/// leva o tamanho e a data do programa); as cópias de outras versões que nenhuma sessão usa mais são apagadas (as em uso
/// o Windows não deixa apagar). Sem dar para copiar, fica o próprio programa. Nos outros sistemas, o próprio programa.
pub fn copia_do_servidor(servidor: &Path, dados: &Path) -> PathBuf {
    if !cfg!(windows) {
        return servidor.to_path_buf();
    }
    copiar(servidor, dados).unwrap_or_else(|_| servidor.to_path_buf())
}

fn copiar(servidor: &Path, dados: &Path) -> io::Result<PathBuf> {
    use std::hash::{Hash, Hasher};
    let meta = fs::metadata(servidor)?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    meta.len().hash(&mut h);
    meta.modified()?.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0).hash(&mut h);
    let nome = format!("escritorio-ias-{:016x}.exe", h.finish());
    fs::create_dir_all(dados)?;
    let destino = dados.join(&nome);
    if !destino.is_file() {
        let tmp = dados.join(format!("{nome}.{}.tmp", std::process::id()));
        fs::copy(servidor, &tmp)?;
        if fs::rename(&tmp, &destino).is_err() {
            let _ = fs::remove_file(&tmp);
            if !destino.is_file() {
                return Err(io::Error::other("não deu para copiar o servidor das outras IAs"));
            }
        }
    }
    if let Ok(entradas) = fs::read_dir(dados) {
        for e in entradas.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n != nome && n.starts_with("escritorio-ias-") && n.ends_with(".exe") {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    Ok(destino)
}

/// As IAs ligadas com o programa instalado (o programa achado fica nos ajustes, para o servidor não procurar de novo) e,
/// no Nemotron e nas cadastradas, com a variável da chave no ambiente (`tem_variavel`, ver
/// [`crate::ajustes::tem_variavel`]).
pub fn ligadas(ajustes: &mut Ajustes, path: Option<&OsStr>, tem_variavel: &dyn Fn(&str) -> bool) -> Vec<(Ia, Modo)> {
    let mut v = Vec::new();
    for ia in ajustes.todas() {
        let programa = ajustes.pronta(ia, path, tem_variavel);
        let Some(a) = ajustes.da_mut(ia) else { continue };
        a.programa = programa;
        if a.programa.is_some() && a.modo.ligado() {
            v.push((ia, a.modo));
        }
    }
    v
}

/// Os argumentos do `claude` para uma sessão: vazio sem nenhuma IA ligada e instalada (e sem as ferramentas de imagem
/// locais) ou sem o servidor; senão grava o
/// arquivo do `--mcp-config` e devolve `--mcp-config=<arquivo>` e `--append-system-prompt <guia>`. O `=` deixa o
/// `--mcp-config` (que aceita vários arquivos) com um só, qualquer que seja o argumento seguinte. O Nemotron e as
/// cadastradas contam só com a variável da chave no ambiente do app (que o Claude Code e o servidor herdam).
pub fn args_do_claude(ajustes: Ajustes, texto_do_guia: &str, servidor: Option<&Path>, path: Option<&OsStr>) -> Vec<String> {
    args_do_claude_com(ajustes, texto_do_guia, servidor, path, &crate::ajustes::tem_variavel)
}

/// O [`args_do_claude`] com a presença das variáveis das chaves dada (os testes não mexem no ambiente).
pub fn args_do_claude_com(mut ajustes: Ajustes, texto_do_guia: &str, servidor: Option<&Path>, path: Option<&OsStr>, tem_variavel: &dyn Fn(&str) -> bool) -> Vec<String> {
    let ligadas = ligadas(&mut ajustes, path, tem_variavel);
    let Some(servidor) = servidor.filter(|s| s.is_file()) else { return Vec::new() };
    // as ferramentas de imagem locais e o controle do computador também precisam do servidor, mesmo sem nenhuma IA
    let computador = ajustes.controle_do_computador && crate::computador::disponivel();
    if ligadas.is_empty() && !ajustes.ferramentas_de_imagem && !computador {
        return Vec::new();
    }
    let servidor = copia_do_servidor(servidor, &ajustes.dados);
    // a tabela de quem faz o quê, com as IAs ligadas e prontas (e o programa achado de cada uma)
    let prontas: Vec<(Ia, PathBuf)> = ligadas.iter().filter_map(|(ia, _)| ajustes.da(*ia).programa.clone().map(|p| (*ia, p))).collect();
    let situacao = Situacao::de(&ajustes, prontas.iter().map(|(ia, p)| (*ia, p.as_path())));
    let rotas = roteamento::tabela(&situacao, &ajustes.escolhas);
    match escrever(&ajustes, &servidor) {
        Ok(arq) => vec![
            format!("--mcp-config={}", arq.display()),
            "--append-system-prompt".to_string(),
            guia::completo(texto_do_guia, &ligadas, &situacao, &rotas, ajustes.ferramentas_de_imagem, computador),
        ],
        Err(e) => {
            eprintln!("escritorio-ias: não consegui gravar {}: {e}", arquivo(&ajustes.dados).display());
            Vec::new()
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::AjustesIa;

    fn programa_falso(dir: &Path, nome: &str) -> PathBuf {
        let f = dir.join(if cfg!(windows) { format!("{nome}.cmd") } else { nome.to_string() });
        fs::write(&f, "x").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&f, fs::Permissions::from_mode(0o755)).unwrap();
        }
        f
    }

    #[test]
    fn sem_ia_ligada_e_instalada_nada_muda() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let servidor = programa_falso(dir.path(), "escritorio-ias");
        let path = std::env::join_paths([&bin]).unwrap();
        let dados = dir.path().join("dados");
        let base = Ajustes { dados: dados.clone(), ..Default::default() };
        // tudo desligado (o padrão)
        programa_falso(&bin, "gemini");
        assert!(args_do_claude(base.clone(), "", Some(&servidor), Some(&path)).is_empty());
        // ligado, mas sem o programa
        let mut so_chatgpt = base.clone();
        so_chatgpt.chatgpt.modo = Modo::Auto;
        assert!(args_do_claude(so_chatgpt, "", Some(&servidor), Some(&path)).is_empty());
        // ligado e instalado, mas sem o servidor
        let mut gemini = base.clone();
        gemini.gemini.modo = Modo::Pedir;
        assert!(args_do_claude(gemini.clone(), "", None, Some(&path)).is_empty());
        assert!(args_do_claude(gemini, "", Some(&dir.path().join("sumiu")), Some(&path)).is_empty());
        assert!(!arquivo(&dados).exists());
    }

    #[test]
    fn com_uma_ia_ligada_grava_o_arquivo_e_passa_o_guia() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let gemini = programa_falso(&bin, "gemini");
        let servidor = programa_falso(dir.path(), "escritorio-ias");
        let path = std::env::join_paths([&bin]).unwrap();
        let dados = dir.path().join("dados").join("outras-ias");
        let mut a = Ajustes { dados: dados.clone(), idioma: "pt".into(), ..Default::default() };
        a.gemini = AjustesIa { modo: Modo::Pedir, limite_diario: 7, programa: None };
        a.chatgpt = AjustesIa { modo: Modo::Auto, limite_diario: 3, programa: None };
        let args = args_do_claude(a, "", Some(&servidor), Some(&path));
        assert_eq!(args.len(), 3);
        assert_eq!(args[0], format!("--mcp-config={}", arquivo(&dados).display()));
        assert_eq!(args[1], "--append-system-prompt");
        assert!(args[2].starts_with(guia::GUIA_PADRAO));
        assert!(args[2].contains("pedir_ao_gemini (Gemini): call it only when the user explicitly asks"));
        // o ChatGPT está ligado, mas o Codex não está instalado: fica de fora
        assert!(!args[2].contains("pedir_ao_chatgpt (ChatGPT)"));
        let mcp: serde_json::Value = serde_json::from_slice(&fs::read(arquivo(&dados)).unwrap()).unwrap();
        let srv = &mcp["mcpServers"]["bullpen"];
        assert_eq!(srv["type"], "stdio");
        let comando = PathBuf::from(srv["command"].as_str().unwrap());
        if cfg!(windows) {
            // a cópia na pasta de dados (o app pode ser atualizado com a sessão aberta)
            assert_eq!(comando.parent(), Some(dados.as_path()));
            assert!(comando.file_name().unwrap().to_string_lossy().starts_with("escritorio-ias-"));
        } else {
            assert_eq!(comando, servidor);
        }
        let lidos: Ajustes = serde_json::from_str(srv["env"]["ESCRITORIO_IAS"].as_str().unwrap()).unwrap();
        assert_eq!(lidos.gemini.programa.as_deref(), Some(gemini.as_path()));
        assert_eq!(lidos.gemini.limite_diario, 7);
        assert_eq!(lidos.chatgpt.programa, None);
        assert_eq!(lidos.dados, dados);
    }

    #[test]
    fn o_nemotron_so_entra_com_a_chave_da_nvidia() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let codex = programa_falso(&bin, "codex");
        let servidor = programa_falso(dir.path(), "escritorio-ias");
        let path = std::env::join_paths([&bin]).unwrap();
        let dados = dir.path().join("dados");
        let mut a = Ajustes { dados: dados.clone(), ..Default::default() };
        a.nemotron = AjustesIa { modo: Modo::Auto, limite_diario: 20, programa: None };
        a.modelo_nemotron = "nvidia/nemotron-3-ultra-550b-a55b".into();
        // o Codex instalado, mas sem a chave: nada
        assert!(args_do_claude_com(a.clone(), "", Some(&servidor), Some(&path), &|_| false).is_empty());
        assert!(!arquivo(&dados).exists());
        // com a chave: o servidor, o guia do Nemotron e o modelo nos ajustes (a chave, não: o Codex a lê do ambiente)
        let args = args_do_claude_com(a, "", Some(&servidor), Some(&path), &|_| true);
        assert_eq!(args.len(), 3);
        assert!(args[2].contains("- Nemotron (pedir_ao_nemotron): It runs nvidia/nemotron-3-ultra-550b-a55b") && args[2].contains("pedir_ao_nemotron (Nemotron): you may call it"), "{}", args[2]);
        let bruto = fs::read_to_string(arquivo(&dados)).unwrap();
        assert!(!bruto.contains("NVIDIA_API_KEY") && !bruto.contains("nvapi-"));
        let mcp: serde_json::Value = serde_json::from_str(&bruto).unwrap();
        let lidos: Ajustes = serde_json::from_str(mcp["mcpServers"]["bullpen"]["env"]["ESCRITORIO_IAS"].as_str().unwrap()).unwrap();
        assert_eq!(lidos.nemotron.programa.as_deref(), Some(codex.as_path()));
        assert_eq!(lidos.modelo_nemotron(), "nvidia/nemotron-3-ultra-550b-a55b");
    }

    #[test]
    fn a_cadastrada_so_entra_com_a_variavel_dela() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let codex = programa_falso(&bin, "codex");
        let servidor = programa_falso(dir.path(), "escritorio-ias");
        let path = std::env::join_paths([&bin]).unwrap();
        let dados = dir.path().join("dados");
        let mut a = Ajustes { dados: dados.clone(), ..Default::default() };
        a.proprias.push(crate::ajustes::testes::propria_de_teste("exemplo_cf", Modo::Auto));
        let ia = Ia::da_chave("exemplo_cf").unwrap();
        // sem a variável dela (só a da NVIDIA): nada
        assert!(args_do_claude_com(a.clone(), "", Some(&servidor), Some(&path), &|v| v == "NVIDIA_API_KEY").is_empty());
        // com ela: a ferramenta dela no guia, com o nome e o "para que serve"
        let args = args_do_claude_com(a, "", Some(&servidor), Some(&path), &|v| v == "EXEMPLO_API_KEY");
        assert_eq!(args.len(), 3);
        assert!(args[2].contains("- Exemplo IA (pedir_ao_exemplo_cf):") && args[2].contains("\"cheap summaries\""), "{}", args[2]);
        let bruto = fs::read_to_string(arquivo(&dados)).unwrap();
        let mcp: serde_json::Value = serde_json::from_str(&bruto).unwrap();
        let lidos: Ajustes = serde_json::from_str(mcp["mcpServers"]["bullpen"]["env"]["ESCRITORIO_IAS"].as_str().unwrap()).unwrap();
        assert_eq!(lidos.da(ia).programa.as_deref(), Some(codex.as_path()));
        assert_eq!(lidos.propria(ia).unwrap().variavel, "EXEMPLO_API_KEY");
    }

    #[test]
    fn o_guia_segue_os_planos_e_a_tabela() {
        use crate::roteamento::{Escolha, PlanoChatgpt, PlanoGoogle, Planos};
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        programa_falso(&bin, "codex");
        programa_falso(&bin, "agy");
        let servidor = programa_falso(dir.path(), "escritorio-ias");
        let path = std::env::join_paths([&bin]).unwrap();
        // ChatGPT Go, Google gratuito e a chave da NVIDIA: as três no automático, as ferramentas de imagem ligadas
        let mut a = Ajustes { dados: dir.path().join("dados"), ferramentas_de_imagem: true, planos: Planos { chatgpt: PlanoChatgpt::Go, google: PlanoGoogle::Gratuito }, ..Default::default() };
        for ia in Ia::TODAS {
            a.da_mut(ia).unwrap().modo = Modo::Auto;
        }
        let args = args_do_claude_com(a.clone(), "", Some(&servidor), Some(&path), &|_| true);
        let g = &args[2];
        assert!(g.starts_with(guia::GUIA_PADRAO) && g.ends_with(guia::GUIA_IMAGENS), "{g}");
        assert!(g.contains("a hard decision: pedir_ao_gemini (Gemini), then pedir_ao_chatgpt (ChatGPT)."), "{g}");
        assert!(g.contains("Generating or editing an image: call gerar_imagem (it uses Gemini, then ChatGPT if that fails)."), "{g}");
        assert!(g.contains("commit message drafts): pedir_ao_nemotron (Nemotron), then pedir_ao_gemini (Gemini)."), "{g}");
        assert!(g.contains("ChatGPT Go plan it runs GPT-6 Luna"), "{g}");
        // uma escolha da pessoa muda a linha; os planos fortes mudam a ordem
        a.escolhas.insert("volume".into(), Escolha { principal: Some(Ia::Chatgpt), alternativa: None });
        a.planos = Planos { chatgpt: PlanoChatgpt::Plus, google: PlanoGoogle::AiPro };
        let g = args_do_claude_com(a, "", Some(&servidor), Some(&path), &|_| true).remove(2);
        assert!(g.contains("commit message drafts): pedir_ao_chatgpt (ChatGPT)."), "{g}");
        assert!(g.contains("a hard decision: pedir_ao_chatgpt (ChatGPT), then pedir_ao_gemini (Gemini)."), "{g}");
        assert!(g.contains("call gerar_imagem (it uses ChatGPT, then Gemini if that fails)"), "{g}");
        // e chegam ao servidor
        let mcp: serde_json::Value = serde_json::from_slice(&fs::read(arquivo(&dir.path().join("dados"))).unwrap()).unwrap();
        let lidos: Ajustes = serde_json::from_str(mcp["mcpServers"]["bullpen"]["env"]["ESCRITORIO_IAS"].as_str().unwrap()).unwrap();
        assert_eq!(lidos.planos.chatgpt, PlanoChatgpt::Plus);
        assert_eq!(lidos.escolhas["volume"].principal, Some(Ia::Chatgpt));
    }

    #[test]
    fn so_as_ferramentas_de_imagem_tambem_passam_o_servidor() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let servidor = programa_falso(dir.path(), "escritorio-ias");
        let path = std::env::join_paths([&bin]).unwrap();
        let dados = dir.path().join("dados");
        // nenhuma IA ligada, só as ferramentas de imagem: o servidor e só o parágrafo delas
        let a = Ajustes { dados: dados.clone(), ferramentas_de_imagem: true, ..Default::default() };
        let args = args_do_claude(a, "texto da pessoa", Some(&servidor), Some(&path));
        assert_eq!(args.len(), 3);
        assert_eq!(args[2], guia::GUIA_IMAGENS);
        let mcp: serde_json::Value = serde_json::from_slice(&fs::read(arquivo(&dados)).unwrap()).unwrap();
        let lidos: Ajustes = serde_json::from_str(mcp["mcpServers"]["bullpen"]["env"]["ESCRITORIO_IAS"].as_str().unwrap()).unwrap();
        assert!(lidos.ferramentas_de_imagem);
        // sem o servidor, nada
        let a = Ajustes { dados, ferramentas_de_imagem: true, ..Default::default() };
        assert!(args_do_claude(a, "", None, Some(&path)).is_empty());
    }

    #[test]
    fn so_o_controle_do_computador_tambem_passa_o_servidor() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let servidor = programa_falso(dir.path(), "escritorio-ias");
        let path = std::env::join_paths([&bin]).unwrap();
        let dados = dir.path().join("dados");
        let a = Ajustes { dados: dados.clone(), controle_do_computador: true, ..Default::default() };
        let args = args_do_claude(a, "texto da pessoa", Some(&servidor), Some(&path));
        if crate::computador::disponivel() {
            assert_eq!(args.len(), 3);
            assert_eq!(args[2], guia::GUIA_COMPUTADOR);
            let mcp: serde_json::Value = serde_json::from_slice(&fs::read(arquivo(&dados)).unwrap()).unwrap();
            let lidos: Ajustes = serde_json::from_str(mcp["mcpServers"]["bullpen"]["env"]["ESCRITORIO_IAS"].as_str().unwrap()).unwrap();
            assert!(lidos.controle_do_computador);
        } else {
            assert!(args.is_empty());
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_copia_do_servidor_e_uma_por_versao() {
        let dir = tempfile::tempdir().unwrap();
        let servidor = dir.path().join("escritorio-ias.exe");
        fs::write(&servidor, "v1").unwrap();
        let dados = dir.path().join("dados");
        let a = copia_do_servidor(&servidor, &dados);
        assert_eq!(copia_do_servidor(&servidor, &dados), a);
        // outra versão: cópia nova, a velha (sem uso) sai
        fs::write(&servidor, "versão 2").unwrap();
        let b = copia_do_servidor(&servidor, &dados);
        assert_ne!(a, b);
        assert!(b.is_file() && !a.exists());
    }
}
