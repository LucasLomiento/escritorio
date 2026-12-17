//! Instala o pacote completo (inclusive o servidor das outras IAs) na mesma pasta do instalar.sh.
//! Só troca a instalação depois de extrair e testar a nova. A pasta de dados e o clone ficam fora da troca.

use super::{Versao, erro_disco};
use flate2::read::GzDecoder;
use rustix::fs::{CWD, RenameFlags, renameat_with};
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

const RAIZ: &str = "escritorio-rs";
const BIN: &str = "libexec/escritorio-rs";
const LIMITE: u64 = 1024 * 1024 * 1024;

fn extrair(pacote: &Path, pasta: &Path) -> io::Result<PathBuf> {
    let invalido = || io::Error::from(io::ErrorKind::InvalidData);
    let mut tar = tar::Archive::new(GzDecoder::new(File::open(pacote)?).take(LIMITE + 1));
    // O empacotador só produz diretórios e arquivos comuns abaixo de escritorio-rs/.
    for (n, entrada) in tar.entries()?.raw(true).enumerate() {
        let mut entrada = entrada?;
        let tipo = entrada.header().entry_type();
        let caminho = entrada.path()?;
        if n >= 4096
            || !(tipo.is_dir() || tipo.is_file())
            || !caminho.starts_with(RAIZ)
            || !caminho.components().all(|c| matches!(c, Component::Normal(_)))
            || !entrada.unpack_in(pasta)?
        {
            return Err(invalido());
        }
    }
    // Consome o rodapé do gzip (CRC) e rejeita arquivos descomprimidos grandes demais.
    let mut gz = tar.into_inner();
    io::copy(&mut gz, &mut io::sink())?;
    let raiz = pasta.join(RAIZ);
    if gz.limit() == 0
        || [BIN, "libexec/escritorio-ias", "bin/escritorio-rs", "bin/abrir-escritorio", "instalar.sh", "share/escritorio-rs.png", "VERSION"]
            .iter()
            .any(|p| !raiz.join(p).is_file())
    {
        return Err(invalido());
    }
    Ok(raiz)
}

fn versao(pasta: &Path) -> Option<Versao> {
    let v = fs::read_to_string(pasta.join("VERSION")).ok()?;
    Versao::ler(v.trim())
}

fn trocar(nova: &Path, destino: &Path, existente: bool) -> io::Result<()> {
    let flags = if existente { RenameFlags::EXCHANGE } else { RenameFlags::NOREPLACE };
    Ok(renameat_with(CWD, nova, CWD, destino, flags)?)
}

pub(super) fn instalar(pacote: &Path, v: Versao) -> Result<PathBuf, String> {
    let casa = std::env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute()).ok_or(tr!("não achei a pasta pessoal"))?;
    instalar_em(pacote, v, &casa)
}

fn instalar_em(pacote: &Path, v: Versao, casa: &Path) -> Result<PathBuf, String> {
    let lib = casa.join(".local/lib");
    let destino = lib.join(RAIZ);
    fs::create_dir_all(&lib).map_err(erro_disco)?;
    let temporaria =
        tempfile::Builder::new().prefix(".office-").permissions(fs::Permissions::from_mode(0o700)).tempdir_in(&lib).map_err(erro_disco)?;
    let nova = extrair(pacote, temporaria.path()).map_err(|e| trf!("não consegui extrair o pacote do Linux ({e})", e))?;
    let invalido = tr!("o programa não iniciou ou a versão no pacote não confere");
    if versao(&nova) != Some(v) {
        return Err(invalido.into());
    }
    // Roda só o modo --version, sem inicializar GPUI ou sessões. Detecta também bibliotecas ausentes.
    let saida = Command::new(nova.join(BIN))
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| trf!("não consegui executar o novo Office ({e})", e))?;
    if !saida.status.success() || String::from_utf8_lossy(&saida.stdout).trim() != v.to_string() {
        return Err(invalido.into());
    }
    // Serializa também duas instâncias com pastas de dados diferentes.
    let trava = File::options().write(true).create(true).truncate(false).open(lib.join(".escritorio-rs.lock")).map_err(erro_disco)?;
    trava.try_lock().map_err(|_| tr!("já há uma atualização do Office em andamento"))?;
    let existente = destino.try_exists().map_err(erro_disco)?;
    if existente {
        let Some(atual) = versao(&destino).filter(|_| !destino.is_symlink() && destino.join(BIN).is_file()) else {
            return Err(trf!("não reconheci a instalação em {pasta}", pasta = destino.display()));
        };
        if atual >= v {
            return Err(tr!("já existe uma instalação desta versão ou de uma mais nova").into());
        }
    }
    trocar(&nova, &destino, existente).map_err(erro_disco)?;
    // Usa a mesma criação de atalhos da instalação normal, sem baixar, copiar o app nem alterar plugins do Claude.
    let atalhos = Command::new("/bin/sh").args(["./instalar.sh", "--atalhos"]).current_dir(&destino).env("HOME", casa).stdin(Stdio::null()).output();
    if !atalhos.is_ok_and(|s| s.status.success()) {
        let restaurar = if existente { trocar(&nova, &destino, true) } else { trocar(&destino, &nova, false) };
        if let Err(e) = restaurar {
            let copia = temporaria.keep();
            return Err(trf!("falha ao restaurar a instalação. Confira {pasta} ({e})", pasta = copia.display(), e));
        }
        return Err(tr!("não consegui registrar os atalhos do Office. A instalação foi desfeita").into());
    }
    Ok(destino.join("bin/escritorio-rs"))
}

#[cfg(test)]
mod testes {
    use super::*;
    use flate2::{Compression, write::GzEncoder};

    fn pacote(dir: &Path, versao: &str, instalador: &str) -> PathBuf {
        let raiz = dir.join("origem");
        let arquivos = [
            ("VERSION", versao),
            (BIN, "#!/bin/sh\n[ \"$1\" = --version ] && echo 1.2.0\n"),
            ("libexec/escritorio-ias", "novo"),
            ("bin/abrir-escritorio", "menu"),
            ("bin/escritorio-rs", "atalho"),
            ("share/escritorio-rs.png", "imagem"),
            ("instalar.sh", instalador),
            ("plugins/README.md", "plugins"),
        ];
        for (nome, conteudo) in arquivos {
            let arq = raiz.join(nome);
            fs::create_dir_all(arq.parent().unwrap()).unwrap();
            fs::write(&arq, conteudo).unwrap();
            fs::set_permissions(&arq, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let caminho = dir.join("pacote.tar.gz");
        let mut tar = tar::Builder::new(GzEncoder::new(File::create(&caminho).unwrap(), Compression::fast()));
        tar.append_dir_all(RAIZ, raiz).unwrap();
        tar.into_inner().unwrap().finish().unwrap();
        caminho
    }

    fn anterior(casa: &Path) -> PathBuf {
        let atual = casa.join(".local/lib/escritorio-rs");
        fs::create_dir_all(atual.join("libexec")).unwrap();
        fs::write(atual.join(BIN), "programa anterior").unwrap();
        fs::write(atual.join("VERSION"), "1.1.0\n").unwrap();
        atual
    }

    #[test]
    fn atualiza_a_pasta_inteira_e_preserva_os_dados() {
        let tmp = tempfile::tempdir().unwrap();
        let casa = tmp.path().join("uma pasta com espaços");
        let atual = anterior(&casa);
        let dados = casa.join(".local/share/escritorio-rs");
        fs::create_dir_all(&dados).unwrap();
        fs::write(dados.join("preferencias.json"), "preferências antigas").unwrap();
        let p = pacote(tmp.path(), "1.2.0\n", "test \"$1\" = --atalhos");
        let reabrir = instalar_em(&p, Versao(1, 2, 0), &casa).unwrap();
        assert_eq!(reabrir, atual.join("bin/escritorio-rs"));
        assert_eq!(versao(&atual), Some(Versao(1, 2, 0)));
        assert_eq!(fs::read_to_string(atual.join("libexec/escritorio-ias")).unwrap(), "novo");
        assert!(atual.join("plugins/README.md").is_file());
        assert_eq!(fs::read_to_string(dados.join("preferencias.json")).unwrap(), "preferências antigas");
        assert!(instalar_em(&p, Versao(1, 2, 0), &casa).is_err());
    }

    #[test]
    fn instala_a_partir_do_clone_sem_substituir_uma_pasta_desconhecida() {
        let tmp = tempfile::tempdir().unwrap();
        let casa = tmp.path().join("casa");
        let destino = casa.join(".local/lib/escritorio-rs");
        let v = Versao(1, 2, 0);
        let p = pacote(tmp.path(), "1.2.0", "exit 1");
        assert!(instalar_em(&p, v, &casa).is_err());
        assert!(!destino.exists());

        let p = pacote(tmp.path(), "1.2.0", "test \"$1\" = --atalhos");
        assert_eq!(instalar_em(&p, v, &casa).unwrap(), destino.join("bin/escritorio-rs"));
        assert_eq!(versao(&destino), Some(v));

        let outra = tmp.path().join("outra");
        let existente = outra.join(".local/lib/escritorio-rs");
        fs::create_dir_all(&existente).unwrap();
        fs::write(existente.join("meu-arquivo"), "preservar").unwrap();
        assert!(instalar_em(&p, v, &outra).is_err());
        assert_eq!(fs::read_to_string(existente.join("meu-arquivo")).unwrap(), "preservar");
    }

    #[test]
    fn erro_de_versao_extracao_ou_atalhos_mantem_o_programa_anterior() {
        let tmp = tempfile::tempdir().unwrap();
        let casa = tmp.path().join("teste");
        let atual = anterior(&casa);
        for (versao_pacote, instalador) in [("1.1.0", "exit 0"), ("1.2.0", "exit 1")] {
            let p = pacote(tmp.path(), versao_pacote, instalador);
            assert!(instalar_em(&p, Versao(1, 2, 0), &casa).is_err());
            assert_eq!(versao(&atual), Some(Versao(1, 1, 0)));
            assert_eq!(fs::read_to_string(atual.join(BIN)).unwrap(), "programa anterior");
        }
        let p = tmp.path().join("pacote.tar.gz");
        fs::write(&p, b"incompleto").unwrap();
        assert!(instalar_em(&p, Versao(1, 2, 0), &casa).is_err());
        let p = pacote(tmp.path(), "1.2.0", "exit 0");
        let mut bytes = fs::read(&p).unwrap();
        bytes.truncate(bytes.len() - 5);
        fs::write(&p, bytes).unwrap();
        assert!(instalar_em(&p, Versao(1, 2, 0), &casa).is_err());
        assert_eq!(fs::read_to_string(atual.join(BIN)).unwrap(), "programa anterior");
    }

    #[test]
    fn nao_descompacta_links_nem_arquivos_fora_da_raiz() {
        let tmp = tempfile::tempdir().unwrap();
        for nome in ["escritorio-rs/link", "outra-pasta/link"] {
            let caminho = tmp.path().join("incorreto.tar.gz");
            let mut tar = tar::Builder::new(GzEncoder::new(File::create(&caminho).unwrap(), Compression::fast()));
            let mut h = tar::Header::new_gnu();
            h.set_size(0);
            h.set_entry_type(tar::EntryType::Symlink);
            tar.append_link(&mut h, nome, "../fora").unwrap();
            tar.into_inner().unwrap().finish().unwrap();
            assert!(extrair(&caminho, tmp.path()).is_err());
            assert!(fs::symlink_metadata(tmp.path().join(nome)).is_err());
        }
    }
}
