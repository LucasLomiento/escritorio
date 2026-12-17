//! Atualizações do Office. A consulta e a transferência são separadas para que só um clique baixe o pacote.
//! A pasta de instaladores do Windows continua disponível como alternativa local ao GitHub.

pub mod github;
#[cfg(target_os = "linux")]
mod linux;

use sha2::{Digest, Sha256};
use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Os argumentos do instalador ao atualizar: calado, sem caixas de mensagem, só para o usuário, sem reiniciar o Windows
/// e abrindo o app de novo no fim (o `[Run]` do `escritorio.iss` lê o `/REABRIR=1`).
#[cfg_attr(not(windows), allow(dead_code))]
pub const ARGUMENTOS: [&str; 5] = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/CURRENTUSER", "/NORESTART", "/REABRIR=1"];

/// De quanto em quanto tempo verificar novamente (além de ao abrir o app e do "Procurar agora").
pub const INTERVALO: std::time::Duration = std::time::Duration::from_secs(30 * 60);

/// Uma versão `x.y.z`, comparada número a número (0.1.10 é mais nova que 0.1.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Versao(pub u64, pub u64, pub u64);

impl Versao {
    /// Só `x.y.z` com três números (sem sufixo como `-beta.1`).
    pub fn ler(s: &str) -> Option<Versao> {
        let mut partes = s.split('.').map(|p| if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) { p.parse::<u64>().ok() } else { None });
        let v = Versao(partes.next()??, partes.next()??, partes.next()??);
        partes.next().is_none().then_some(v)
    }

    /// A versão deste programa.
    pub fn atual() -> Versao {
        Versao::ler(env!("CARGO_PKG_VERSION")).unwrap_or(Versao(0, 0, 0))
    }
}

impl fmt::Display for Versao {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// A versão no nome do instalador (`Escritorio-0.1.10-setup.exe`; maiúsculas e minúsculas tanto faz, como no Windows).
/// Outros nomes ficam de fora.
pub fn versao_do_instalador(nome: &str) -> Option<Versao> {
    let n = nome.to_ascii_lowercase();
    Versao::ler(n.strip_prefix("escritorio-")?.strip_suffix("-setup.exe")?)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instalador {
    pub versao: Versao,
    pub origem: Origem,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origem {
    Pasta(PathBuf),
    GitHub(github::Pacote),
}

impl Instalador {
    pub fn acao(&self) -> &'static str {
        match self.origem {
            Origem::Pasta(_) => tr!("Instalar"),
            Origem::GitHub(_) => tr!("Baixar e instalar"),
        }
    }
}

/// Os instaladores da pasta (arquivos com o nome no padrão), do mais novo para o mais velho.
fn listar(pasta: &Path) -> std::io::Result<Vec<(Versao, PathBuf)>> {
    let mut lista: Vec<_> = std::fs::read_dir(pasta)?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| Some((versao_do_instalador(e.file_name().to_str()?)?, e.path())))
        .collect();
    lista.sort_by_key(|(versao, _)| std::cmp::Reverse(*versao));
    Ok(lista)
}

/// O `<setup>.sha256` ao lado do instalador.
pub fn arquivo_sha256(setup: &Path) -> PathBuf {
    let mut s = setup.as_os_str().to_os_string();
    s.push(".sha256");
    PathBuf::from(s)
}

/// O hash do `.sha256` (o formato do `sha256sum`, que o `gerar.ps1` escreve: `<hash>  <nome>`), em minúsculas.
pub fn ler_sha256(texto: &str) -> Option<String> {
    let h = texto.trim_start_matches('\u{feff}').split_whitespace().next()?;
    (h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| h.to_ascii_lowercase())
}

/// O SHA-256 do arquivo, em hexadecimal minúsculo.
pub fn sha256_do_arquivo(caminho: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(caminho)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Confere o instalador com o `.sha256` ao lado; o erro diz por que não dá para instalar.
pub fn conferir(setup: &Path) -> Result<(), String> {
    let arq = arquivo_sha256(setup);
    let nome = arq.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let texto = std::fs::read_to_string(&arq).map_err(|_| trf!("falta o {nome} ao lado do instalador", nome))?;
    let esperado = ler_sha256(&texto).ok_or_else(|| trf!("o {nome} não tem um SHA-256 válido", nome))?;
    let achado = sha256_do_arquivo(setup).map_err(|e| trf!("não consegui ler o instalador ({e})", e))?;
    if achado != esperado {
        return Err(trf!("o instalador não confere com o {nome} (mudou ou está incompleto)", nome));
    }
    Ok(())
}

/// O que a procura achou.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resultado {
    /// Nenhum instalador mais novo que a versão atual.
    EmDia,
    /// Um instalador local conferido ou os metadados de um pacote disponível para download.
    Disponivel(Instalador),
    /// O mais novo não confere (ou não tem `.sha256`): não é oferecido.
    Recusado { versao: Versao, motivo: String },
    /// A pasta não tem nenhum `Escritorio-<versão>-setup.exe`.
    SemInstalador,
    /// Há uma release mais nova, mas o pacote deste sistema ainda não foi publicado.
    SemPacote(Versao),
    Erro(String),
}

impl Resultado {
    pub fn texto(&self) -> String {
        match self {
            Resultado::EmDia => tr!("Você está na versão mais nova.").into(),
            Resultado::Disponivel(i) => trf!("Versão {versao} disponível.", versao = i.versao),
            Resultado::Recusado { versao, motivo } => trf!("A versão {versao} está na pasta, mas não será instalada: {motivo}.", versao, motivo),
            Resultado::SemInstalador => tr!("Nenhum instalador na pasta (Escritorio-<versão>-setup.exe).").into(),
            Resultado::SemPacote(versao) => trf!("A versão {versao} ainda não tem pacote para este sistema.", versao),
            Resultado::Erro(e) => trf!("Não deu para procurar: {e}.", e),
        }
    }
}

/// Procura na pasta um instalador mais novo que `atual` e confere o dele.
pub fn procurar(pasta: &Path, atual: Versao) -> Resultado {
    let lista = match listar(pasta) {
        Ok(l) => l,
        Err(e) => return Resultado::Erro(trf!("não consegui ler a pasta {pasta} ({e})", pasta = pasta.display(), e)),
    };
    let Some((versao, caminho)) = lista.into_iter().next() else { return Resultado::SemInstalador };
    if versao <= atual {
        return Resultado::EmDia;
    }
    match conferir(&caminho) {
        Ok(()) => Resultado::Disponivel(Instalador { versao, origem: Origem::Pasta(caminho) }),
        Err(motivo) => Resultado::Recusado { versao, motivo },
    }
}

/// O que oferecer com as duas fontes: o GitHub (a principal) e a pasta local (a segunda, para instalar o que se compila
/// aqui). A versão mais nova disponível ganha; com a mesma versão nas duas, a do GitHub. Sem nada para instalar: um
/// instalador da pasta recusado (o `.sha256` não confere) aparece, para quem compila saber; depois, a resposta do
/// GitHub, se ele respondeu; senão, a da pasta.
pub fn combinar(github: Option<Resultado>, pasta: Option<Resultado>) -> Resultado {
    let versao = |r: &Option<Resultado>| match r {
        Some(Resultado::Disponivel(i)) => Some(i.versao),
        _ => None,
    };
    match (versao(&github), versao(&pasta)) {
        (Some(g), Some(p)) => return if p > g { pasta.unwrap() } else { github.unwrap() },
        (Some(_), None) => return github.unwrap(),
        (None, Some(_)) => return pasta.unwrap(),
        (None, None) => {}
    }
    if matches!(pasta, Some(Resultado::Recusado { .. })) {
        return pasta.unwrap();
    }
    match (github, pasta) {
        (Some(g), _) if !matches!(g, Resultado::Erro(_)) => g,
        // o GitHub não respondeu e a pasta está vazia: o erro dele diz mais
        (Some(g), Some(Resultado::SemInstalador)) => g,
        (_, Some(p)) => p,
        (Some(g), None) => g,
        (None, None) => Resultado::EmDia,
    }
}

/// "1 sessão aberta" / "3 sessões abertas".
pub fn sessoes_abertas(n: usize) -> String {
    trn!(n, "{n} sessão aberta", "{n} sessões abertas")
}

/// Abre o instalador desligado do app: sem console, num grupo próprio e, se der, fora do job em que o app estiver (o
/// terminal que abriu o app pode ter um job que encerra tudo ao fechar). O app fecha em seguida; o instalador segue.
/// Devolve o PID dele.
#[cfg(windows)]
fn abrir_instalador(setup: &Path) -> std::io::Result<u32> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use windows_sys::Win32::System::Threading::{CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS};
    let mut cmd = Command::new(setup);
    cmd.args(ARGUMENTOS).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Some(d) = setup.parent() {
        cmd.current_dir(d);
    }
    let base = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP;
    let filho = match cmd.creation_flags(base | CREATE_BREAKAWAY_FROM_JOB).spawn() {
        Ok(f) => f,
        // o job do app não deixa sair dele: o instalador fica no job (que não é do app: vive depois que ele fechar)
        Err(e) if e.raw_os_error() == Some(windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED as i32) => cmd.creation_flags(base).spawn()?,
        Err(e) => return Err(e),
    };
    // largar o Child fecha só o handle: o processo continua
    Ok(filho.id())
}

/// O diretório temporário só é mantido enquanto o download estiver em uso.
pub struct Pronto {
    caminho: PathBuf,
    pasta: Option<tempfile::TempDir>,
    versao: Versao,
}

fn erro_disco(e: std::io::Error) -> String {
    trf!("não consegui gravar a atualização ({e})", e)
}

impl Instalador {
    pub fn preparar(&self, progresso: impl FnMut(u8) -> bool) -> Result<Pronto, String> {
        match &self.origem {
            Origem::Pasta(caminho) => {
                conferir(caminho)?;
                Ok(Pronto { caminho: caminho.clone(), pasta: None, versao: self.versao })
            }
            Origem::GitHub(pacote) => {
                let pasta = pasta_temporaria().map_err(erro_disco)?;
                let caminho = pacote.baixar(pasta.path(), progresso)?;
                Ok(Pronto { caminho, pasta: Some(pasta), versao: self.versao })
            }
        }
    }
}

#[cfg(not(windows))]
fn pasta_temporaria() -> std::io::Result<tempfile::TempDir> {
    use std::os::unix::fs::PermissionsExt;
    tempfile::Builder::new().prefix("office-").permissions(std::fs::Permissions::from_mode(0o700)).tempdir()
}

#[cfg(windows)]
fn pasta_temporaria() -> std::io::Result<tempfile::TempDir> {
    let raiz = nucleo::Config::padrao().dados.join("atualizacoes");
    std::fs::create_dir_all(&raiz)?;
    tempfile::Builder::new().prefix("office-").tempdir_in(raiz)
}

/// No Windows, o instalador ainda está aberto ao sair. Na próxima abertura, tira só os
/// instaladores de versões já instaladas. O Windows pode ainda estar soltando o .exe.
#[cfg(windows)]
pub fn limpar_downloads() {
    let raiz = nucleo::Config::padrao().dados.join("atualizacoes");
    let Ok(pastas) = std::fs::read_dir(raiz) else { return };
    for pasta in pastas.flatten() {
        if !pasta.file_type().is_ok_and(|t| t.is_dir()) || !pasta.file_name().to_string_lossy().starts_with("office-") {
            continue;
        }
        for (versao, caminho) in listar(&pasta.path()).unwrap_or_default() {
            if versao <= Versao::atual() {
                let _ = std::fs::remove_file(caminho);
            }
        }
        let _ = std::fs::remove_dir(pasta.path());
    }
}

pub enum DepoisDeInstalar {
    #[cfg(target_os = "linux")]
    Reabrir(PathBuf),
    #[cfg(windows)]
    Fechar,
}

impl Pronto {
    #[cfg(windows)]
    pub fn instalar(self) -> Result<DepoisDeInstalar, String> {
        let pid = abrir_instalador(&self.caminho).map_err(|e| trf!("não consegui abrir o instalador ({e})", e))?;
        log::info!("instalador da versão {} aberto (PID {pid})", self.versao);
        if let Some(pasta) = self.pasta {
            let _ = pasta.keep();
        }
        Ok(DepoisDeInstalar::Fechar)
    }

    #[cfg(target_os = "linux")]
    pub fn instalar(self) -> Result<DepoisDeInstalar, String> {
        if self.pasta.is_none() {
            return Err(tr!("a atualização por pasta é só do Windows").into());
        }
        linux::instalar(&self.caminho, self.versao).map(DepoisDeInstalar::Reabrir)
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    pub fn instalar(self) -> Result<DepoisDeInstalar, String> {
        Err(tr!("não há pacote pronto para este sistema. Compile o Office pelo código-fonte").into())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pasta(nome: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("escritorio-atualizacao-{}-{nome}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn setup(dir: &Path, nome: &str, conteudo: &[u8], sha: Option<&str>) -> PathBuf {
        let p = dir.join(nome);
        std::fs::write(&p, conteudo).unwrap();
        if let Some(s) = sha {
            std::fs::write(arquivo_sha256(&p), s).unwrap();
        }
        p
    }

    fn hash(b: &[u8]) -> String {
        Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
    }

    #[test]
    fn versoes_numericas() {
        assert_eq!(Versao::ler("0.1.10"), Some(Versao(0, 1, 10)));
        assert!(Versao::ler("0.1.10") > Versao::ler("0.1.9"));
        assert!(Versao::ler("1.0.0") > Versao::ler("0.99.99"));
        for ruim in ["", "1", "1.2", "1.2.3.4", "1.2.x", "1.2.3-beta.1", "1..3", " 1.2.3", "+1.2.3"] {
            assert_eq!(Versao::ler(ruim), None, "{ruim}");
        }
        assert_eq!(Versao(0, 1, 10).to_string(), "0.1.10");
        assert_eq!(Versao::atual().to_string(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn nomes_dos_instaladores() {
        assert_eq!(versao_do_instalador("Escritorio-0.1.10-setup.exe"), Some(Versao(0, 1, 10)));
        assert_eq!(versao_do_instalador("escritorio-2.0.1-SETUP.EXE"), Some(Versao(2, 0, 1)));
        for fora in ["Escritorio-0.1.10-setup.exe.sha256", "Escritorio-0.1-setup.exe", "Escritorio-0.1.2-beta.1-setup.exe", "Outro-0.1.10-setup.exe", "Escritorio-0.1.10.exe"] {
            assert_eq!(versao_do_instalador(fora), None, "{fora}");
        }
    }

    #[test]
    fn le_o_sha256_do_gerar() {
        let h = "a".repeat(64);
        assert_eq!(ler_sha256(&format!("{h}  Escritorio-0.1.2-setup.exe\n")), Some(h.clone()));
        assert_eq!(ler_sha256(&format!("\u{feff}{}\r\n", h.to_uppercase())), Some(h.clone()));
        assert_eq!(ler_sha256("abc  x.exe"), None);
        assert_eq!(ler_sha256(&format!("{}  x.exe", "g".repeat(64))), None);
        assert_eq!(ler_sha256(""), None);
    }

    #[test]
    fn escolhe_a_mais_nova_maior_que_a_atual() {
        let d = pasta("escolhe");
        let b9 = b"nove";
        let b10 = b"dez";
        setup(&d, "Escritorio-0.1.9-setup.exe", b9, Some(&format!("{}  Escritorio-0.1.9-setup.exe\n", hash(b9))));
        setup(&d, "Escritorio-0.1.10-setup.exe", b10, Some(&format!("{}  Escritorio-0.1.10-setup.exe\n", hash(b10))));
        setup(&d, "Escritorio-0.2-setup.exe", b"fora do padrao", None);
        setup(&d, "leia-me.txt", b"", None);
        std::fs::create_dir_all(d.join("Escritorio-9.9.9-setup.exe")).unwrap();
        let lista = listar(&d).unwrap();
        assert_eq!(lista, vec![(Versao(0, 1, 10), d.join("Escritorio-0.1.10-setup.exe")), (Versao(0, 1, 9), d.join("Escritorio-0.1.9-setup.exe"))]);
        match procurar(&d, Versao(0, 1, 2)) {
            Resultado::Disponivel(i) => {
                assert_eq!(i.versao, Versao(0, 1, 10));
                assert_eq!(i.origem, Origem::Pasta(d.join("Escritorio-0.1.10-setup.exe")));
            }
            r => panic!("{r:?}"),
        }
        assert_eq!(procurar(&d, Versao(0, 1, 10)), Resultado::EmDia);
        assert_eq!(procurar(&d, Versao(1, 0, 0)), Resultado::EmDia);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sem_sha256_ou_com_hash_diferente_nao_oferece() {
        let d = pasta("sha");
        setup(&d, "Escritorio-0.3.0-setup.exe", b"sem hash", None);
        match procurar(&d, Versao(0, 1, 0)) {
            Resultado::Recusado { versao, motivo } => {
                assert_eq!(versao, Versao(0, 3, 0));
                assert!(motivo.contains("falta o Escritorio-0.3.0-setup.exe.sha256"), "{motivo}");
            }
            r => panic!("{r:?}"),
        }
        std::fs::write(d.join("Escritorio-0.3.0-setup.exe.sha256"), format!("{}  Escritorio-0.3.0-setup.exe\n", hash(b"outro conteudo"))).unwrap();
        match procurar(&d, Versao(0, 1, 0)) {
            Resultado::Recusado { motivo, .. } => assert!(motivo.contains("não confere"), "{motivo}"),
            r => panic!("{r:?}"),
        }
        std::fs::write(d.join("Escritorio-0.3.0-setup.exe.sha256"), "lixo").unwrap();
        match procurar(&d, Versao(0, 1, 0)) {
            Resultado::Recusado { motivo, .. } => assert!(motivo.contains("não tem um SHA-256 válido"), "{motivo}"),
            r => panic!("{r:?}"),
        }
        std::fs::write(d.join("Escritorio-0.3.0-setup.exe.sha256"), hash(b"sem hash")).unwrap();
        assert!(matches!(procurar(&d, Versao(0, 1, 0)), Resultado::Disponivel(_)));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn pasta_vazia_ou_que_nao_existe() {
        let d = pasta("vazia");
        assert_eq!(procurar(&d, Versao(0, 1, 0)), Resultado::SemInstalador);
        assert!(matches!(procurar(&d.join("nao-existe"), Versao(0, 1, 0)), Resultado::Erro(_)));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn o_github_primeiro_e_a_pasta_depois() {
        let disponivel = |v: &str, pasta: bool| {
            let versao = Versao::ler(v).unwrap();
            if pasta {
                return Resultado::Disponivel(Instalador { versao, origem: Origem::Pasta(PathBuf::from(format!("Escritorio-{v}-setup.exe"))) });
            }
            let Resultado::Disponivel(mut i) = github::testes::oferta() else { panic!("a oferta de teste") };
            i.versao = versao;
            Resultado::Disponivel(i)
        };
        let origem = |r: &Resultado| match r {
            Resultado::Disponivel(Instalador { origem: Origem::GitHub(_), versao }) => format!("github:{versao}"),
            Resultado::Disponivel(Instalador { origem: Origem::Pasta(_), versao }) => format!("pasta:{versao}"),
            outro => format!("{outro:?}"),
        };
        // a mais nova ganha; empate, o GitHub
        assert_eq!(origem(&combinar(Some(disponivel("0.2.4", false)), Some(disponivel("0.2.5", true)))), "pasta:0.2.5");
        assert_eq!(origem(&combinar(Some(disponivel("0.2.6", false)), Some(disponivel("0.2.5", true)))), "github:0.2.6");
        assert_eq!(origem(&combinar(Some(disponivel("0.2.5", false)), Some(disponivel("0.2.5", true)))), "github:0.2.5");
        // só uma tem o que instalar
        assert_eq!(origem(&combinar(Some(Resultado::EmDia), Some(disponivel("0.2.5", true)))), "pasta:0.2.5");
        assert_eq!(origem(&combinar(Some(Resultado::Erro("sem rede".into())), Some(disponivel("0.2.5", true)))), "pasta:0.2.5");
        assert_eq!(origem(&combinar(Some(disponivel("0.2.5", false)), Some(Resultado::SemInstalador))), "github:0.2.5");
        // nada para instalar: o recusado da pasta aparece; senão o GitHub; sem rede, a pasta
        let recusado = Resultado::Recusado { versao: Versao::ler("0.2.9").unwrap(), motivo: "x".into() };
        assert_eq!(combinar(Some(Resultado::EmDia), Some(recusado.clone())), recusado);
        assert_eq!(combinar(Some(Resultado::EmDia), Some(Resultado::SemInstalador)), Resultado::EmDia);
        assert_eq!(combinar(Some(Resultado::Erro("sem rede".into())), Some(Resultado::EmDia)), Resultado::EmDia);
        assert_eq!(combinar(Some(Resultado::Erro("sem rede".into())), Some(Resultado::SemInstalador)), Resultado::Erro("sem rede".into()));
        // uma fonte só: a resposta dela
        assert_eq!(combinar(None, Some(Resultado::SemInstalador)), Resultado::SemInstalador);
        assert_eq!(combinar(Some(Resultado::EmDia), None), Resultado::EmDia);
    }

    #[test]
    fn textos() {
        assert_eq!(sessoes_abertas(1), "1 sessão aberta");
        assert_eq!(sessoes_abertas(3), "3 sessões abertas");
        assert_eq!(Resultado::EmDia.texto(), "Você está na versão mais nova.");
        assert_eq!(Resultado::Disponivel(Instalador { versao: Versao(0, 2, 0), origem: Origem::Pasta(PathBuf::new()) }).texto(), "Versão 0.2.0 disponível.");
    }
}
