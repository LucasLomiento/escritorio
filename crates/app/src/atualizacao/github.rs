//! Releases públicas do Office. A procura só lê o JSON. A tag, o nome e o digest ficam presos à oferta
//! que a pessoa aceitou, mesmo se outra versão virar "latest" antes do clique.

use super::{Instalador, Origem, Resultado, Versao, erro_disco, ler_sha256};
use reqwest::blocking::{Client, Response};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const API: &str = "https://api.github.com/repos/LucasLomiento/escritorio/releases/latest";
pub const RELEASES: &str = "https://github.com/LucasLomiento/escritorio/releases";
const MAX_PACOTE: u64 = 512 * 1024 * 1024;
const MAX_SHA: u64 = 4096;
const CONSULTA: Duration = Duration::from_secs(20);

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Arquivo>,
}

#[derive(Deserialize)]
struct Arquivo {
    name: String,
    state: String,
    size: u64,
    digest: Option<String>,
    browser_download_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pacote {
    tag: String,
    nome: String,
    pub tamanho: u64,
    digest: Option<String>,
    com_sha: bool,
}

impl Pacote {
    pub fn notas(&self) -> String {
        format!("{RELEASES}/tag/{}", self.tag)
    }

    fn url(&self) -> String {
        format!("{RELEASES}/download/{}/{}", self.tag, self.nome)
    }

    /// Usa o SHA-256 do GitHub e/ou o publicado pelo empacotador. Se houver ambos, têm que coincidir.
    fn esperado(&self, sha: Option<&str>) -> Result<String, String> {
        let erro = || tr!("o SHA-256 publicado é inválido ou não confere com o do GitHub").to_string();
        if self.com_sha {
            let texto = sha.ok_or_else(erro)?;
            let hash = ler_sha256(texto).ok_or_else(erro)?;
            let mut partes = texto.split_whitespace().skip(1);
            if partes.next().is_some_and(|nome| nome.trim_start_matches('*') != self.nome)
                || partes.next().is_some()
                || self.digest.as_ref().is_some_and(|d| *d != hash)
            {
                return Err(erro());
            }
            Ok(hash)
        } else {
            self.digest.clone().ok_or_else(erro)
        }
    }

    /// Só depois de "Baixar e instalar". O callback devolve false se o usuário cancelou.
    pub fn baixar(&self, pasta: &Path, mut progresso: impl FnMut(u8) -> bool) -> Result<PathBuf, String> {
        if !progresso(0) {
            return Err(tr!("Download cancelado.").into());
        }
        let cliente = cliente()?;
        let url = self.url();
        let sha = if self.com_sha {
            let dados = ler_limitado(obter(&cliente, &format!("{url}.sha256"), CONSULTA)?, MAX_SHA)?;
            Some(String::from_utf8(dados).map_err(|_| tr!("o arquivo .sha256 é inválido"))?)
        } else {
            None
        };
        let hash = self.esperado(sha.as_deref())?;
        if !progresso(0) {
            return Err(tr!("Download cancelado.").into());
        }
        let resposta = obter(&cliente, &url, Duration::from_secs(600))?;
        if resposta.content_length().is_some_and(|n| n != self.tamanho) {
            return Err(tr!("o tamanho do pacote difere do publicado").into());
        }
        let caminho = pasta.join(&self.nome);
        let arquivo = std::fs::File::create_new(&caminho).map_err(erro_disco)?;
        copiar(resposta, &arquivo, self.tamanho, &hash, progresso)?;
        arquivo.sync_all().map_err(erro_disco)?;
        Ok(caminho)
    }
}

/// A leitura é limitada também quando o servidor não envia Content-Length.
fn copiar(mut origem: impl Read, mut destino: impl Write, tamanho: u64, esperado: &str, mut progresso: impl FnMut(u8) -> bool) -> Result<(), String> {
    let mut sha = Sha256::new();
    let mut n = 0;
    let mut buf = vec![0; 64 * 1024];
    loop {
        let lidos = origem.read(&mut buf).map_err(|_| tr!("a conexão foi interrompida durante o download"))?;
        if lidos == 0 {
            break;
        }
        n += lidos as u64;
        if n > tamanho {
            return Err(tr!("o tamanho do pacote difere do publicado").into());
        }
        if !progresso((n * 100 / tamanho) as u8) {
            return Err(tr!("Download cancelado.").into());
        }
        destino.write_all(&buf[..lidos]).map_err(erro_disco)?;
        sha.update(&buf[..lidos]);
    }
    if n != tamanho || format!("{:x}", sha.finalize()) != esperado {
        return Err(tr!("o pacote está incompleto ou o SHA-256 não confere").into());
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Plataforma {
    Linux,
    Windows,
}

fn plataforma() -> Option<Plataforma> {
    if cfg!(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu")) {
        Some(Plataforma::Linux)
    } else if cfg!(all(windows, target_arch = "x86_64")) {
        Some(Plataforma::Windows)
    } else {
        None
    }
}

pub fn suportado() -> bool {
    plataforma().is_some()
}

fn interpretar(json: &[u8], atual: Versao, sistema: Plataforma) -> Resultado {
    let Ok(release) = serde_json::from_slice::<Release>(json) else {
        return Resultado::Erro(tr!("resposta inválida do GitHub").into());
    };
    if release.draft || release.prerelease {
        return Resultado::EmDia;
    }
    let tag = release.tag_name;
    let numero = tag.strip_prefix('v').unwrap_or(&tag);
    let Some(versao) = Versao::ler(numero).filter(|v| v.to_string() == numero) else {
        return Resultado::Erro(tr!("a tag da release não é uma versão estável").into());
    };
    if versao <= atual {
        return Resultado::EmDia;
    }
    let nome = match sistema {
        Plataforma::Linux => "escritorio-rs-x86_64-linux.tar.gz".to_owned(),
        Plataforma::Windows => format!("Escritorio-{versao}-setup.exe"),
    };
    let achar = |nome: &str| release.assets.iter().find(|a| a.name == nome && a.state == "uploaded");
    let Some(arquivo) = achar(&nome) else {
        return Resultado::SemPacote(versao);
    };
    let url = format!("{RELEASES}/download/{tag}/{nome}");
    let sha = achar(&format!("{nome}.sha256"));
    if arquivo.browser_download_url != url
        || !(1..=MAX_PACOTE).contains(&arquivo.size)
        || sha.is_some_and(|s| s.browser_download_url != format!("{url}.sha256") || !(1..=MAX_SHA).contains(&s.size))
    {
        return Resultado::Erro(tr!("o endereço ou tamanho do pacote no GitHub é inválido").into());
    }
    let digest = match arquivo.digest.as_deref() {
        Some(d) => match d.strip_prefix("sha256:").filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())) {
            Some(h) => Some(h.to_ascii_lowercase()),
            None => return Resultado::Erro(tr!("o GitHub informou um SHA-256 inválido").into()),
        },
        None if sha.is_some() => None,
        None => return Resultado::Erro(tr!("a release não tem SHA-256 para este pacote").into()),
    };
    let pacote = Pacote { tag, nome, tamanho: arquivo.size, digest, com_sha: sha.is_some() };
    Resultado::Disponivel(Instalador { versao, origem: Origem::GitHub(pacote) })
}

fn redirecionamento_permitido(url: &reqwest::Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(
            url.host_str(),
            Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com" | "github-releases.githubusercontent.com")
        )
}

fn cliente() -> Result<Client, String> {
    Client::builder()
        .user_agent("Office-Updater")
        .https_only(true)
        .referer(false)
        .connect_timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::custom(|tentativa| {
            if tentativa.previous().len() <= 4 && redirecionamento_permitido(tentativa.url()) { tentativa.follow() } else { tentativa.stop() }
        }))
        .build()
        .map_err(|_| tr!("não consegui iniciar a conexão HTTPS").into())
}

fn obter(cliente: &Client, url: &str, prazo: Duration) -> Result<Response, String> {
    let mut pedido = cliente.get(url).timeout(prazo);
    if url == API {
        pedido = pedido.header(reqwest::header::ACCEPT, "application/vnd.github+json");
    }
    let resposta = pedido.send().map_err(|e| {
        if e.is_timeout() { tr!("o GitHub demorou para responder") } else { tr!("não consegui acessar o GitHub. Confira sua conexão") }
    })?;
    match resposta.status().as_u16() {
        200 => Ok(resposta),
        403 | 429 => Err(tr!("o GitHub limitou as consultas. Tente mais tarde").into()),
        404 if url == API => Err(tr!("nenhuma release pública disponível no GitHub").into()),
        codigo => Err(trf!("o GitHub respondeu com HTTP {codigo}", codigo)),
    }
}

fn ler_limitado(origem: impl Read, limite: u64) -> Result<Vec<u8>, String> {
    let mut dados = Vec::new();
    origem.take(limite + 1).read_to_end(&mut dados).map_err(|_| tr!("não consegui ler a resposta do GitHub"))?;
    if dados.len() as u64 > limite {
        return Err(tr!("a resposta do GitHub passou do tamanho esperado").into());
    }
    Ok(dados)
}

pub fn procurar(atual: Versao) -> Resultado {
    let Some(sistema) = plataforma() else {
        return Resultado::Erro(tr!("não há pacote pronto para este sistema. Compile o Office pelo código-fonte").into());
    };
    match cliente().and_then(|c| obter(&c, API, CONSULTA)).and_then(|r| ler_limitado(r, 2 * 1024 * 1024)) {
        Ok(json) => interpretar(&json, atual, sistema),
        Err(e) => Resultado::Erro(e),
    }
}

#[cfg(test)]
pub(crate) mod testes {
    use super::*;
    use serde_json::{Value, json};

    const LINUX: &str = "escritorio-rs-x86_64-linux.tar.gz";
    const WINDOWS: &str = "Escritorio-1.10.0-setup.exe";

    fn arquivo(nome: &str) -> Value {
        json!({
            "name": nome, "state": "uploaded", "size": 123,
            "digest": format!("sha256:{}", "a".repeat(64)),
            "browser_download_url": format!("{RELEASES}/download/v1.10.0/{nome}")
        })
    }

    fn release() -> Value {
        json!({
            "tag_name": "v1.10.0", "prerelease": false, "draft": false,
            "assets": [arquivo("source.zip"), arquivo(WINDOWS), arquivo(LINUX), arquivo(&format!("{LINUX}.sha256"))]
        })
    }

    fn ler(json: &Value, sistema: Plataforma) -> Resultado {
        interpretar(&serde_json::to_vec(json).unwrap(), Versao(1, 9, 9), sistema)
    }

    pub(crate) fn oferta() -> Resultado {
        ler(&release(), Plataforma::Linux)
    }

    #[test]
    fn escolhe_o_pacote_da_plataforma_e_fixa_a_tag() {
        for (sistema, nome) in [(Plataforma::Linux, LINUX), (Plataforma::Windows, WINDOWS)] {
            let Resultado::Disponivel(i) = ler(&release(), sistema) else { panic!() };
            assert_eq!(i.versao, Versao(1, 10, 0));
            let Origem::GitHub(p) = i.origem else { panic!() };
            assert_eq!(p.url(), format!("{RELEASES}/download/v1.10.0/{nome}"));
            assert_eq!(p.notas(), format!("{RELEASES}/tag/v1.10.0"));
            assert_eq!(p.tamanho, 123);
        }
        let sem_v = release().to_string().replace("v1.10.0", "1.10.0");
        assert!(matches!(interpretar(sem_v.as_bytes(), Versao(0, 2, 2), Plataforma::Windows), Resultado::Disponivel(_)));
    }

    #[test]
    fn nao_oferece_instalada_antiga_rascunho_ou_previa() {
        let mut r = release();
        for v in [Versao(1, 10, 0), Versao(2, 0, 0)] {
            assert_eq!(interpretar(r.to_string().as_bytes(), v, Plataforma::Linux), Resultado::EmDia);
        }
        r["tag_name"] = json!("v1.11.0-beta.1");
        for campo in ["draft", "prerelease"] {
            r[campo] = json!(true);
            assert_eq!(ler(&r, Plataforma::Linux), Resultado::EmDia);
            r[campo] = json!(false);
        }
        for tag in ["", "v1.2", "v1.11.0-beta", "v1.011.0", "../1.11.0"] {
            r["tag_name"] = json!(tag);
            assert!(matches!(ler(&r, Plataforma::Linux), Resultado::Erro(_)));
        }
        assert!(matches!(interpretar(b"invalid", Versao::atual(), Plataforma::Windows), Resultado::Erro(_)));
    }

    #[test]
    fn release_so_de_linux_nao_tenta_instalar_no_windows() {
        let mut r = release();
        r["assets"] = json!([arquivo(LINUX), arquivo("Escritorio-1.9.0-setup.exe")]);
        assert_eq!(ler(&r, Plataforma::Windows), Resultado::SemPacote(Versao(1, 10, 0)));
        assert!(matches!(ler(&r, Plataforma::Linux), Resultado::Disponivel(_)));
        r["assets"][0]["state"] = json!("starter");
        assert_eq!(ler(&r, Plataforma::Linux), Resultado::SemPacote(Versao(1, 10, 0)));
    }

    #[test]
    fn recusa_tamanho_endereco_e_hash_invalidos() {
        for (campo, valor) in [
            ("size", json!(0)),
            ("size", json!(MAX_PACOTE + 1)),
            ("browser_download_url", json!("https://example.com/setup.exe")),
            ("browser_download_url", json!(format!("{RELEASES}/download/v1.9.0/{WINDOWS}"))),
            ("digest", json!("sha256:ruim")),
            ("digest", Value::Null),
        ] {
            let mut r = release();
            r["assets"][1][campo] = valor;
            assert!(matches!(ler(&r, Plataforma::Windows), Resultado::Erro(_)), "{campo}");
        }
        assert!(ler_limitado(&b"abc"[..], 2).is_err());
        assert_eq!(ler_limitado(&b"abc"[..], 3).unwrap(), b"abc");
    }

    #[test]
    fn so_redireciona_para_os_arquivos_do_github_por_https() {
        let aceita = |s| redirecionamento_permitido(&reqwest::Url::parse(s).unwrap());
        assert!(aceita("https://release-assets.githubusercontent.com/meu-pacote"));
        for ruim in [
            "http://objects.githubusercontent.com/pacote",
            "https://objects.githubusercontent.com:8443/",
            "https://github.com.evil.test/",
            "https://user@release-assets.githubusercontent.com/",
        ] {
            assert!(!aceita(ruim));
        }
    }

    #[test]
    fn confere_digest_e_arquivo_sha256_sem_aceitar_divergencia() {
        let ler_pacote = |r: &Value, sistema| {
            let Resultado::Disponivel(Instalador { origem: Origem::GitHub(p), .. }) = ler(r, sistema) else { panic!() };
            p
        };
        let mut r = release();
        let hash = "a".repeat(64);
        let p = ler_pacote(&r, Plataforma::Windows);
        assert_eq!(p.esperado(None).unwrap(), hash);
        let p = ler_pacote(&r, Plataforma::Linux);
        assert_eq!(p.esperado(Some(&format!("{}  {LINUX}\n", hash.to_uppercase()))).unwrap(), hash);
        assert!(p.esperado(None).is_err());
        assert!(p.esperado(Some(&format!("{hash}  arquivo-errado"))).is_err());
        assert!(p.esperado(Some(&"b".repeat(64))).is_err());
        r["assets"][2]["digest"] = Value::Null;
        let p = ler_pacote(&r, Plataforma::Linux);
        assert_eq!(p.esperado(Some(&hash)).unwrap(), hash);
        assert!(p.esperado(Some("inválido")).is_err());
    }

    #[test]
    fn transfere_em_partes_e_recusa_arquivo_corrompido_truncado_ou_cancelado() {
        let bytes = vec![7; 200_001];
        let tamanho = bytes.len() as u64;
        let hash = format!("{:x}", Sha256::digest(&bytes));
        let mut gravado = Vec::new();
        let mut andamento = Vec::new();
        copiar(bytes.as_slice(), &mut gravado, tamanho, &hash, |n| {
            andamento.push(n);
            true
        })
        .unwrap();
        assert_eq!(gravado, bytes);
        assert_eq!(andamento.last(), Some(&100));
        assert!(andamento.len() > 1 && andamento.is_sorted());
        for limite in [tamanho - 1, tamanho + 1] {
            assert!(copiar(bytes.as_slice(), std::io::sink(), limite, &hash, |_| true).is_err());
        }
        assert!(copiar(bytes.as_slice(), std::io::sink(), tamanho, &"0".repeat(64), |_| true).is_err());
        let mut parcial = Vec::new();
        assert!(copiar(bytes.as_slice(), &mut parcial, tamanho, &hash, |n| n < 50).is_err());
        assert!(!parcial.is_empty() && parcial.len() < bytes.len());
    }

    #[test]
    fn cancelar_antes_de_baixar_nao_prossegue_ate_o_github() {
        let Resultado::Disponivel(i) = oferta() else { panic!() };
        let pasta = tempfile::tempdir().unwrap();
        let Origem::GitHub(pacote) = i.origem else { panic!() };
        assert_eq!(pacote.baixar(pasta.path(), |_| false), Err("Download cancelado.".into()));
        assert_eq!(pasta.path().read_dir().unwrap().count(), 0);
    }
}
