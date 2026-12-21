//! O que cada conversa tinha da última vez: o modo de permissão, o Remote Control ligado ou desligado, o modelo e o
//! esforço escolhidos, pelo id da sessão do Claude Code. O Claude Code não guarda isso na conversa (um `--resume` volta no
//! modo e no modelo padrão), então o app guarda na pasta de dados dele (`<dados>/ajustes-das-conversas.json`, nunca no
//! `~/.claude`) e passa de novo ao reabrir (`--permission-mode`, `--model`, `--effort`, `--remote-control`).
//!
//! Quem anota: a conversa nativa (o modo e o Remote Control que o Claude Code confirma; o modelo e o esforço que você
//! escolhe), e as sessões no terminal (o que veio na abertura e o que muda depois no transcript: o modo e o modelo).

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Mutex;

use nucleo::tipos::Ms;
use serde::{Deserialize, Serialize};

use crate::nativo::protocolo::ESFORCOS;
use crate::permissoes::MODES;
use crate::ultima::e_id_de_sessao;

/// Conversas lembradas no arquivo (as mais antigas saem).
pub const MAX_CONVERSAS: usize = 2_000;

/// Os ajustes de uma conversa. Cada campo é opcional: `None` = não se sabe (vale o padrão do Claude Code ou o das
/// Configurações). Como mudança ([`AjustesDaConversa::mesclar`]), `None` não mexe e um texto vazio apaga.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AjustesDaConversa {
    /// O modo de permissão (`default`, `acceptEdits`, `plan`, `auto`, `dontAsk`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modo: Option<String>,
    /// O Remote Control ligado.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remoto: Option<bool>,
    /// O modelo escolhido (o valor do seletor ou do `/model`: `opus`, `sonnet[1m]`, `claude-opus-5-5`…).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modelo: Option<String>,
    /// O esforço escolhido (`low` … `max`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub esforco: Option<String>,
    /// As pastas a mais em que ele trabalha (`--add-dir`); como mudança, a lista inteira.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pastas: Option<Vec<String>>,
    /// Quando mudou por último (as mais antigas saem do arquivo primeiro).
    pub em: Ms,
}

impl AjustesDaConversa {
    /// Nada a dizer.
    pub fn vazio(&self) -> bool {
        self.modo.is_none() && self.remoto.is_none() && self.modelo.is_none() && self.esforco.is_none() && self.pastas.is_none()
    }

    /// Aplica uma mudança (os campos `Some`; texto vazio apaga). Diz se mudou alguma coisa.
    pub fn mesclar(&mut self, d: &AjustesDaConversa) -> bool {
        fn campo(alvo: &mut Option<String>, novo: &Option<String>) -> bool {
            let Some(n) = novo else { return false };
            let n = (!n.is_empty()).then(|| n.clone());
            let mudou = *alvo != n;
            *alvo = n;
            mudou
        }
        let mut mudou = campo(&mut self.modo, &d.modo) | campo(&mut self.modelo, &d.modelo) | campo(&mut self.esforco, &d.esforco);
        if let Some(r) = d.remoto {
            mudou |= self.remoto != Some(r);
            self.remoto = Some(r);
        }
        if let Some(p) = &d.pastas {
            mudou |= self.pastas.as_ref() != Some(p);
            self.pastas = Some(p.clone());
        }
        mudou
    }

    /// Os argumentos do `claude` para voltar assim (sem o Remote Control: no terminal vai como `--remote-control`, na
    /// conversa nativa pelo pedido `remote_control`). Só os valores que o Claude Code aceita.
    pub fn args(&self) -> Vec<String> {
        let mut a = Vec::new();
        if let Some(m) = self.modo.as_deref().and_then(modo_valido) {
            a.extend(["--permission-mode".to_string(), m.to_string()]);
        }
        if let Some(m) = self.modelo.as_deref().filter(|m| modelo_valido(m) && *m != "default") {
            a.extend(["--model".to_string(), m.to_string()]);
        }
        if let Some(e) = self.esforco.as_deref().filter(|e| ESFORCOS.contains(e)) {
            a.extend(["--effort".to_string(), e.to_string()]);
        }
        // a opção leva uma lista: uma por pasta, com o "=" para não engolir o que vem depois
        a.extend(self.pastas.iter().flatten().map(|p| format!("--add-dir={p}")));
        a
    }
}

/// O modo de permissão que dá para pedir ao Claude Code (o `manual` das versões novas é o `default`). O
/// `bypassPermissions` fica de fora: só com a pessoa pedindo, nunca lembrado.
pub fn modo_valido(m: &str) -> Option<&'static str> {
    let m = if m == "manual" { "default" } else { m };
    MODES.iter().copied().find(|x| *x == m)
}

/// Um nome de modelo que dá para passar ao Claude Code.
pub fn modelo_valido(m: &str) -> bool {
    (1..=80).contains(&m.chars().count()) && m.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '[' | ']' | '-'))
}

/// O arquivo das conversas lembradas. Sem arquivo (testes), só na memória.
pub struct Memoria {
    arquivo: Option<PathBuf>,
    trinco: Mutex<HashMap<String, AjustesDaConversa>>,
}

impl Memoria {
    pub fn nova(arquivo: Option<PathBuf>) -> Memoria {
        Memoria { arquivo, trinco: Mutex::new(HashMap::new()) }
    }

    fn todas(&self, na_memoria: &HashMap<String, AjustesDaConversa>) -> BTreeMap<String, AjustesDaConversa> {
        match &self.arquivo {
            // lido de novo a cada vez: outra janela do app pode ter gravado
            Some(a) => std::fs::read_to_string(a).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default(),
            None => na_memoria.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        }
    }

    /// O que a conversa tinha (`None` = nada lembrado).
    pub fn ler(&self, sessao: &str) -> Option<AjustesDaConversa> {
        if !e_id_de_sessao(sessao) {
            return None;
        }
        let g = self.trinco.lock().unwrap_or_else(|e| e.into_inner());
        self.todas(&g).remove(sessao).filter(|a| !a.vazio())
    }

    /// Anota uma mudança na conversa (grava só se mudou). Diz se gravou.
    pub fn mudar(&self, sessao: &str, d: &AjustesDaConversa, agora: Ms) -> bool {
        if !e_id_de_sessao(sessao) || d.vazio() {
            return false;
        }
        let mut g = self.trinco.lock().unwrap_or_else(|e| e.into_inner());
        let mut todas = self.todas(&g);
        let a = todas.entry(sessao.to_string()).or_default();
        if !a.mesclar(d) {
            return false;
        }
        a.em = agora;
        if todas.len() > MAX_CONVERSAS {
            let mut por_data: Vec<(Ms, String)> = todas.iter().map(|(k, v)| (v.em, k.clone())).collect();
            por_data.sort();
            for (_, k) in por_data.into_iter().take(todas.len() - MAX_CONVERSAS) {
                todas.remove(&k);
            }
        }
        match &self.arquivo {
            Some(arq) => gravar(arq, &todas).is_ok(),
            None => {
                *g = todas.into_iter().collect();
                true
            }
        }
    }
}

/// Grava de uma vez (arquivo temporário + rename), criando a pasta.
fn gravar(arq: &std::path::Path, todas: &BTreeMap<String, AjustesDaConversa>) -> std::io::Result<()> {
    if let Some(d) = arq.parent() {
        std::fs::create_dir_all(d)?;
    }
    let nome = arq.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = arq.with_file_name(format!("{nome}.{}.tmp", std::process::id()));
    std::fs::write(&tmp, serde_json::to_vec_pretty(todas).unwrap_or_default())?;
    std::fs::rename(&tmp, arq).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    const A: &str = "0f8fad5b-d9cb-469f-a165-70867728950e";
    const B: &str = "11111111-2222-4333-8444-555555555555";

    fn ajustes(modo: Option<&str>, remoto: Option<bool>, modelo: Option<&str>, esforco: Option<&str>) -> AjustesDaConversa {
        AjustesDaConversa { modo: modo.map(String::from), remoto, modelo: modelo.map(String::from), esforco: esforco.map(String::from), em: 0, pastas: None }
    }

    #[test]
    fn args_so_com_o_que_o_claude_code_aceita() {
        assert!(AjustesDaConversa::default().args().is_empty());
        let a = ajustes(Some("auto"), Some(true), Some("sonnet[1m]"), Some("xhigh"));
        assert_eq!(a.args(), ["--permission-mode", "auto", "--model", "sonnet[1m]", "--effort", "xhigh"]);
        // o "manual" das versões novas é o "default", que todas aceitam
        assert_eq!(ajustes(Some("manual"), None, None, None).args(), ["--permission-mode", "default"]);
        // o que não presta fica de fora (o arquivo pode ter sido editado à mão)
        let ruim = ajustes(Some("bypassPermissions"), None, Some("um modelo; rm"), Some("altíssimo"));
        assert!(ruim.args().is_empty());
        assert!(ajustes(None, None, Some("default"), None).args().is_empty());
    }

    #[test]
    fn mesclar_muda_so_o_que_veio_e_texto_vazio_apaga() {
        let mut a = ajustes(Some("auto"), Some(true), Some("opus"), Some("high"));
        assert!(!a.mesclar(&ajustes(Some("auto"), None, None, None)));
        assert!(a.mesclar(&ajustes(None, Some(false), Some(""), None)));
        assert_eq!(a, ajustes(Some("auto"), Some(false), None, Some("high")));
    }

    #[test]
    fn grava_le_e_guarda_so_as_mais_recentes() {
        let dir = tempfile::tempdir().unwrap();
        let arq = dir.path().join("dados").join("ajustes-das-conversas.json");
        let m = Memoria::nova(Some(arq.clone()));
        assert!(m.ler(A).is_none());
        assert!(m.mudar(A, &ajustes(Some("auto"), Some(true), None, None), 10));
        // o mesmo de novo: não grava
        assert!(!m.mudar(A, &ajustes(Some("auto"), None, None, None), 11));
        assert!(m.mudar(A, &ajustes(None, None, Some("sonnet"), Some("low")), 12));
        // outra instância (o app reaberto) lê o mesmo
        let lida = Memoria::nova(Some(arq.clone())).ler(A).unwrap();
        assert_eq!(lida, AjustesDaConversa { em: 12, ..ajustes(Some("auto"), Some(true), Some("sonnet"), Some("low")) });
        assert!(m.ler(B).is_none());
        // ids que não são de sessão não entram
        assert!(!m.mudar("../x", &ajustes(Some("auto"), None, None, None), 13));
        assert!(m.ler("../x").is_none());
        // nada de arquivo temporário sobrando
        assert!(std::fs::read_dir(arq.parent().unwrap()).unwrap().flatten().all(|e| !e.path().to_string_lossy().ends_with(".tmp")));
        // um arquivo ilegível vira vazio (e é regravado na próxima mudança)
        std::fs::write(&arq, "{nada").unwrap();
        assert!(m.ler(A).is_none());
        assert!(m.mudar(B, &ajustes(Some("plan"), None, None, None), 14));
        assert_eq!(m.ler(B).unwrap().modo.as_deref(), Some("plan"));
    }

    #[test]
    fn sem_arquivo_fica_na_memoria() {
        let m = Memoria::nova(None);
        assert!(m.mudar(A, &ajustes(Some("acceptEdits"), None, None, None), 1));
        assert_eq!(m.ler(A).unwrap().modo.as_deref(), Some("acceptEdits"));
    }

    #[test]
    fn as_mais_antigas_saem() {
        let m = Memoria::nova(None);
        for i in 0..(MAX_CONVERSAS + 3) {
            let id = format!("{:08x}-0000-4000-8000-000000000000", i);
            assert!(m.mudar(&id, &ajustes(Some("auto"), None, None, None), i as Ms));
        }
        assert!(m.ler("00000000-0000-4000-8000-000000000000").is_none());
        assert!(m.ler("00000002-0000-4000-8000-000000000000").is_none());
        assert!(m.ler("00000003-0000-4000-8000-000000000000").is_some());
    }
}
