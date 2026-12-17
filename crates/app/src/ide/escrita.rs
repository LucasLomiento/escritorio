//! Escrita da IDE (port de `server/ide/escrita.ts`): salvar um arquivo, criar arquivo ou pasta, renomear/mover e mandar
//! para a lixeira. Tudo parte da pasta da sala e passa pela mesma trava (nada de caminho absoluto, "..", NUL ou link que
//! aponte para fora). Nada dentro de .git é tocado, a pasta da sala em si não muda e nada é apagado de vez: o que sai
//! vai para a lixeira do sistema (`gio trash`, a mesma do gerenciador de arquivos).

use super::{relativo_seguro, resolver_aba, resolver_dentro, MAX_TEXT_BYTES};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

/// Identifica o conteúdo que o editor abriu: salvar por cima de outra versão pede confirmação.
pub fn versao_de(conteudo: &[u8]) -> String {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    conteudo.hash(&mut h);
    format!("{:016x}{:x}", h.finish(), conteudo.len())
}

/// A versão do arquivo no disco agora (None se não existe ou não dá para ler).
pub fn versao_no_disco(raiz: &Path, rel: &str) -> Option<String> {
    let real = resolver_aba(raiz, rel)?;
    std::fs::read(real).ok().map(|b| versao_de(&b))
}

fn sem_git(rel: &str) -> Result<(), String> {
    if rel.split('/').any(|p| p == ".git") {
        return Err(tr!("a pasta .git não é alterada pela IDE").into());
    }
    Ok(())
}

fn nome_valido(nome: &str) -> Result<(), String> {
    if nome.is_empty() || nome == "." || nome == ".." || nome.contains('\0') || nome.len() > 255 {
        return Err(trf!("nome inválido: {nome}", nome));
    }
    Ok(())
}

pub enum Salvar {
    Ok { versao: String },
    /// O arquivo mudou no disco desde que foi aberto.
    Mudou,
}

/// Grava o texto num arquivo que já existe. `versao` é a que o editor abriu: se o arquivo mudou no disco desde então
/// (um agente mexeu), devolve `Mudou`, a não ser que `forcar`. Grava no lugar (mesmo inode: permissões e links ficam).
pub fn salvar(raiz: &Path, rel: &str, texto: &str, versao: Option<&str>, forcar: bool) -> Result<Salvar, String> {
    if texto.len() as u64 > MAX_TEXT_BYTES {
        return Err(tr!("arquivo grande demais para o editor").into());
    }
    // arquivo avulso (aberto por um link de fora da sala): o próprio caminho; senão, dentro da sala
    let real = if nucleo::caminhos::e_absoluto(rel) {
        resolver_aba(raiz, rel).ok_or(tr!("não encontrado"))?
    } else {
        let r = relativo_seguro(rel).filter(|r| !r.is_empty()).ok_or(tr!("caminho ausente"))?;
        resolver_dentro(raiz, &r).ok_or(tr!("não encontrado"))?
    };
    sem_git(&real.to_string_lossy())?;
    if !real.is_file() {
        return Err(tr!("não é um arquivo").into());
    }
    if !forcar {
        let atual = std::fs::read(&real).map(|b| versao_de(&b)).map_err(|e| e.to_string())?;
        if versao != Some(atual.as_str()) {
            return Ok(Salvar::Mudou);
        }
    }
    std::fs::write(&real, texto.as_bytes()).map_err(|e| e.to_string())?;
    Ok(Salvar::Ok { versao: versao_de(texto.as_bytes()) })
}

/// Onde fica um item novo: a parte que já existe é resolvida (e conferida dentro da sala); o resto são nomes novos,
/// criados como pastas no meio do caminho (como no Zed: "pasta/nova/arquivo.ts" cria as pastas).
fn novo_local(raiz: &Path, rel: &str) -> Result<(String, PathBuf), String> {
    let r = relativo_seguro(rel).filter(|r| !r.is_empty()).ok_or(tr!("caminho ausente"))?;
    sem_git(&r)?;
    let partes: Vec<&str> = r.split('/').collect();
    for p in &partes {
        nome_valido(p)?;
    }
    for k in (0..=partes.len()).rev() {
        let Some(real) = resolver_dentro(raiz, &partes[..k].join("/")) else { continue };
        if k == partes.len() {
            return Err(trf!("já existe: {r}", r));
        }
        if !real.is_dir() {
            return Err(trf!("{pasta} não é uma pasta", pasta = partes[..k].join("/")));
        }
        let primeiro = real.join(partes[k]);
        if primeiro.symlink_metadata().is_ok() {
            return Err(trf!("já existe: {r}", r = partes[..=k].join("/")));
        }
        let meio: PathBuf = partes[k..partes.len() - 1].iter().fold(real.clone(), |p, n| p.join(n));
        if k + 1 < partes.len() {
            std::fs::create_dir_all(&meio).map_err(|e| e.to_string())?;
        }
        return Ok((r.clone(), meio.join(partes[partes.len() - 1])));
    }
    Err(tr!("pasta do projeto não encontrada").into())
}

/// Cria um arquivo vazio ou uma pasta (com as pastas do meio do caminho).
pub fn criar(raiz: &Path, rel: &str, pasta: bool) -> Result<String, String> {
    let (r, alvo) = novo_local(raiz, rel)?;
    if pasta {
        std::fs::create_dir(&alvo).map_err(|e| e.to_string())?;
    } else {
        std::fs::OpenOptions::new().write(true).create_new(true).open(&alvo).map_err(|e| e.to_string())?;
    }
    Ok(r)
}

/// Um arquivo novo com estes bytes (a imagem colada na árvore). O nome não pode existir.
pub fn criar_com(raiz: &Path, rel: &str, bytes: &[u8]) -> Result<String, String> {
    use std::io::Write;
    let (r, alvo) = novo_local(raiz, rel)?;
    std::fs::OpenOptions::new().write(true).create_new(true).open(&alvo).and_then(|mut f| f.write_all(bytes)).map_err(|e| e.to_string())?;
    Ok(r)
}

/// O primeiro nome livre na pasta `dir` da sala a partir de `nome`, como o VS Code: `image.png`, `image-1.png`…
pub fn nome_livre_em(raiz: &Path, dir: &str, nome: &str) -> String {
    let base = resolver_dentro(raiz, dir);
    let (corpo, ext) = crate::colagem::corpo_e_extensao(nome);
    crate::colagem::nome_livre(|n| base.as_ref().is_some_and(|b| b.join(n).symlink_metadata().is_ok()), corpo, ext)
}

/// Copia um arquivo ou uma pasta (de fora, como os copiados no Explorador, ou da própria sala) para dentro de `dir`,
/// com um nome livre (`nome-1.ext` se já houver). Devolve o caminho novo, relativo à sala.
pub fn copiar_para(raiz: &Path, origem: &Path, dir: &str) -> Result<String, String> {
    let nome = origem.file_name().map(|n| n.to_string_lossy().to_string()).ok_or(tr!("caminho inválido"))?;
    let meta = std::fs::metadata(origem).map_err(|e| trf!("não deu para ler {arquivo}: {e}", arquivo = origem.display(), e))?;
    let livre = nome_livre_em(raiz, dir, &nome);
    let (r, alvo) = novo_local(raiz, &if dir.is_empty() { livre } else { format!("{dir}/{livre}") })?;
    if meta.is_dir() {
        let dentro_dela = match (std::fs::canonicalize(origem), alvo.parent().map(std::fs::canonicalize)) {
            (Ok(o), Some(Ok(p))) => p.starts_with(o),
            _ => false,
        };
        if dentro_dela {
            return Err(tr!("não dá para copiar uma pasta para dentro dela mesma").into());
        }
        copiar_pasta(origem, &alvo).map_err(|e| e.to_string())?;
    } else {
        std::fs::copy(origem, &alvo).map_err(|e| e.to_string())?;
    }
    Ok(r)
}

/// O primeiro nome livre em `dir` para "Manter os dois", como o Explorador do Windows: `nome (1).ext`, `nome (2).ext`…
/// (numa pasta o número vai no fim: `pasta (1)`).
pub fn nome_livre_dos_dois(raiz: &Path, dir: &str, nome: &str, pasta: bool) -> String {
    let base = resolver_dentro(raiz, dir);
    let existe = |n: &str| base.as_ref().is_some_and(|b| b.join(n).symlink_metadata().is_ok());
    let (corpo, ext) = if pasta { (nome, "") } else { crate::colagem::corpo_e_extensao(nome) };
    let com = |n: u32| if ext.is_empty() { format!("{corpo} ({n})") } else { format!("{corpo} ({n}).{ext}") };
    (1u32..10_000).map(com).find(|n| !existe(n)).unwrap_or_else(|| com(10_000))
}

/// Copia um item da sala (`de`) para `para`, também na sala; `para` não pode existir. Devolve o caminho novo.
pub fn copiar_como(raiz: &Path, de: &str, para: &str) -> Result<String, String> {
    let (_, origem) = local_de(raiz, de)?;
    let meta = std::fs::metadata(&origem).map_err(|_| tr!("não encontrado"))?;
    let destino = relativo_seguro(para).ok_or(tr!("caminho inválido"))?;
    if meta.is_dir() && (destino == de || destino.starts_with(&format!("{de}/"))) {
        return Err(tr!("não dá para copiar uma pasta para dentro dela mesma").into());
    }
    let (r, alvo) = novo_local(raiz, &destino)?;
    if meta.is_dir() {
        copiar_pasta(&origem, &alvo).map_err(|e| e.to_string())?;
    } else {
        std::fs::copy(&origem, &alvo).map_err(|e| e.to_string())?;
    }
    Ok(r)
}

/// Copia a pasta com tudo dentro. Links para pastas ficam de fora (não dá volta); links para arquivos viram cópias.
fn copiar_pasta(de: &Path, para: &Path) -> std::io::Result<()> {
    std::fs::create_dir(para)?;
    for e in std::fs::read_dir(de)? {
        let e = e?;
        let (origem, destino) = (e.path(), para.join(e.file_name()));
        if e.file_type()?.is_dir() {
            copiar_pasta(&origem, &destino)?;
        } else if origem.is_file() {
            std::fs::copy(&origem, &destino)?;
        }
    }
    Ok(())
}

/// O lugar de um item que já existe, sem seguir o próprio item (um link é renomeado ou apagado como link).
fn local_de(raiz: &Path, rel: &str) -> Result<(String, PathBuf), String> {
    let r = relativo_seguro(rel).filter(|r| !r.is_empty()).ok_or(tr!("a pasta do projeto não pode ser alterada"))?;
    sem_git(&r)?;
    let (pai, nome) = match r.rsplit_once('/') {
        Some((p, n)) => (p.to_string(), n.to_string()),
        None => (String::new(), r.clone()),
    };
    nome_valido(&nome)?;
    let pai_real = resolver_dentro(raiz, &pai).ok_or(tr!("não encontrado"))?;
    Ok((r, pai_real.join(nome)))
}

/// Renomeia ou move (para outra pasta da sala). O destino não pode existir.
pub fn renomear(raiz: &Path, de: &str, para: &str) -> Result<String, String> {
    let (origem, full) = local_de(raiz, de)?;
    if full.symlink_metadata().is_err() {
        return Err(tr!("não encontrado").into());
    }
    let destino = relativo_seguro(para).ok_or(tr!("caminho inválido"))?;
    if destino == origem {
        return Ok(destino);
    }
    if destino.starts_with(&format!("{origem}/")) {
        return Err(tr!("não dá para mover uma pasta para dentro dela mesma").into());
    }
    let (r, alvo) = novo_local(raiz, &destino)?;
    std::fs::rename(&full, &alvo).map_err(|e| e.to_string())?;
    Ok(r)
}

/// Manda itens da sala para a lixeira (não apaga de vez). Devolve os que foram.
pub fn para_lixeira(raiz: &Path, rels: &[String]) -> Result<Vec<String>, String> {
    let mut foram = Vec::new();
    for rel in rels {
        let (r, full) = local_de(raiz, rel)?;
        if !lixeira(&full) {
            return Err(trf!("não deu para mandar para a lixeira: {r}", r));
        }
        foram.push(r);
    }
    Ok(foram)
}

/// Manda uma pasta inteira para a lixeira (dá para recuperar de lá), tentando por alguns segundos: no Windows, um
/// programa que acabou de sair dela pode segurá-la um pouco.
pub fn pasta_para_lixeira(pasta: &Path) -> Result<(), String> {
    let (Some(pai), Some(nome)) = (pasta.parent(), pasta.file_name()) else { return Err(tr!("esta pasta não pode ir para a lixeira").into()) };
    let nome = nome.to_string_lossy().to_string();
    let mut erro = String::new();
    for _ in 0..15 {
        match para_lixeira(pai, std::slice::from_ref(&nome)) {
            Ok(_) => return Ok(()),
            Err(e) => erro = e,
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    Err(erro)
}

/// Um item para a lixeira: o `gio trash` no Linux; no Windows, a Lixeira do sistema (`SHFileOperationW` com desfazer,
/// sem perguntar nem mostrar progresso).
#[cfg(all(not(windows), not(test)))]
fn lixeira(full: &Path) -> bool {
    std::process::Command::new("gio").arg("trash").arg("--").arg(full).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success())
}

#[cfg(all(windows, not(test)))]
fn lixeira(full: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW, SHFileOperationW};
    // a operação não aceita o prefixo `\\?\` do canonicalize; a lista termina em dois zeros
    let texto = full.to_string_lossy();
    let caminho = texto.strip_prefix(r"\\?\").unwrap_or(&texto);
    let mut de: Vec<u16> = std::ffi::OsStr::new(caminho).encode_wide().collect();
    if de.contains(&0) {
        return false;
    }
    de.extend([0, 0]);
    // SAFETY: a estrutura é montada aqui; `de` vive até o fim da chamada.
    unsafe {
        let mut op: SHFILEOPSTRUCTW = std::mem::zeroed();
        op.wFunc = FO_DELETE;
        op.pFrom = de.as_ptr();
        op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16;
        SHFileOperationW(&mut op) == 0 && op.fAnyOperationsAborted == 0
    }
}

/// Nos testes, a lixeira do sistema fica de fora: o item vai para `target/teste/lixeira`.
#[cfg(test)]
fn lixeira(full: &Path) -> bool {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let pasta = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/teste/lixeira");
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let nome = format!("{}-{n}-{}", std::process::id(), full.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
    std::fs::create_dir_all(&pasta).is_ok() && std::fs::rename(full, pasta.join(nome)).is_ok()
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pasta_de_teste(nome: &str) -> PathBuf {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/teste/ide").join(nome);
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn criar_renomear_e_salvar_com_versao() {
        let raiz = pasta_de_teste("escrita");
        assert_eq!(criar(&raiz, "a/b/c.txt", false).unwrap(), "a/b/c.txt");
        assert!(raiz.join("a/b/c.txt").is_file());
        assert!(criar(&raiz, "a/b/c.txt", false).is_err());
        assert!(criar(&raiz, "../fora.txt", false).is_err());
        assert!(criar(&raiz, ".git/x", false).is_err());
        assert_eq!(renomear(&raiz, "a/b/c.txt", "d.txt").unwrap(), "d.txt");
        assert!(renomear(&raiz, "a", "a/dentro").is_err());
        let v = versao_no_disco(&raiz, "d.txt").unwrap();
        assert!(matches!(salvar(&raiz, "d.txt", "oi", Some(&v), false).unwrap(), Salvar::Ok { .. }));
        // a versão antiga já não vale: o arquivo mudou
        assert!(matches!(salvar(&raiz, "d.txt", "tchau", Some(&v), false).unwrap(), Salvar::Mudou));
        assert!(matches!(salvar(&raiz, "d.txt", "tchau", None, true).unwrap(), Salvar::Ok { .. }));
        assert_eq!(std::fs::read_to_string(raiz.join("d.txt")).unwrap(), "tchau");
    }

    #[test]
    fn colar_imagem_e_copiar_arquivos() {
        let raiz = pasta_de_teste("colar");
        assert_eq!(nome_livre_em(&raiz, "", "image.png"), "image.png");
        assert_eq!(criar_com(&raiz, "fotos/image.png", b"png").unwrap(), "fotos/image.png");
        assert_eq!(nome_livre_em(&raiz, "fotos", "image.png"), "image-1.png");
        assert_eq!(criar_com(&raiz, "fotos/image-1.png", b"png").unwrap(), "fotos/image-1.png");
        assert_eq!(nome_livre_em(&raiz, "fotos", "image.png"), "image-2.png");
        assert!(criar_com(&raiz, "fotos/image.png", b"outro").is_err());
        assert!(criar_com(&raiz, ".git/image.png", b"png").is_err());
        // de fora da sala: um arquivo e uma pasta com subpasta
        let fora = pasta_de_teste("colar-fora");
        std::fs::write(fora.join("relatório final.pdf"), "pdf").unwrap();
        std::fs::create_dir_all(fora.join("docs/sub")).unwrap();
        std::fs::write(fora.join("docs/sub/a.txt"), "a").unwrap();
        assert_eq!(copiar_para(&raiz, &fora.join("relatório final.pdf"), "fotos").unwrap(), "fotos/relatório final.pdf");
        assert_eq!(copiar_para(&raiz, &fora.join("relatório final.pdf"), "fotos").unwrap(), "fotos/relatório final-1.pdf");
        assert_eq!(copiar_para(&raiz, &fora.join("docs"), "").unwrap(), "docs");
        assert_eq!(std::fs::read_to_string(raiz.join("docs/sub/a.txt")).unwrap(), "a");
        // a pasta da sala para dentro dela mesma, não
        assert!(copiar_para(&raiz, &raiz.join("docs"), "docs/sub").is_err());
        assert!(copiar_para(&raiz, &fora.join("não existe.txt"), "").is_err());
    }

    #[test]
    fn copiar_dentro_da_sala_e_nome_dos_dois() {
        let raiz = pasta_de_teste("copiar-como");
        criar(&raiz, "a/b/c.txt", false).unwrap();
        criar(&raiz, "d", true).unwrap();
        assert_eq!(copiar_como(&raiz, "a/b/c.txt", "d/c.txt").unwrap(), "d/c.txt");
        assert!(copiar_como(&raiz, "a/b/c.txt", "d/c.txt").is_err(), "o destino já existe");
        assert_eq!(copiar_como(&raiz, "a", "d/a").unwrap(), "d/a");
        assert!(raiz.join("d/a/b/c.txt").is_file());
        assert!(copiar_como(&raiz, "a", "a/b/a").is_err(), "a pasta para dentro dela mesma");
        assert!(copiar_como(&raiz, "a/b/c.txt", "../fora.txt").is_err());
        assert_eq!(nome_livre_dos_dois(&raiz, "d", "c.txt", false), "c (1).txt");
        criar(&raiz, "d/c (1).txt", false).unwrap();
        assert_eq!(nome_livre_dos_dois(&raiz, "d", "c.txt", false), "c (2).txt");
        assert_eq!(nome_livre_dos_dois(&raiz, "d", "a", true), "a (1)");
        // a pasta com ponto no nome não perde o fim
        criar(&raiz, "v1.2", true).unwrap();
        assert_eq!(nome_livre_dos_dois(&raiz, "", "v1.2", true), "v1.2 (1)");
    }
}
