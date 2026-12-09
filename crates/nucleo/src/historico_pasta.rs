//! O histórico de uma pasta, como o da extensão do VS Code (o relógio no topo da conversa): as conversas do Claude Code
//! feitas na pasta e nas subpastas dela, de todas as contas, abertas ou fechadas, da mais recente para a mais antiga,
//! sem limite de idade. O Claude guarda a conversa da pasta `X` em `<conta>/projects/<X com tudo que não é letra ou
//! número trocado por "-">/<sessão>.jsonl`; as subpastas viram nomes que começam pelo da pasta e um "-" (o que também
//! pega pastas irmãs, como `X-y`): o `cwd` gravado no começo do transcript é que decide. Lê o começo e o fim de cada
//! transcript uma vez (o título, os horários, os pedidos do usuário para a busca) e guarda enquanto o arquivo não muda
//! (data e tamanho): abrir de novo só olha as datas. Só lê.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::historico::{agente_aberto, eh_id_de_sessao, ler_meta_e_pedidos, Meta, SessaoRecente};
use crate::tipos::AgentInfo;

/// Uma conversa do histórico da pasta.
#[derive(Clone, Debug, PartialEq)]
pub struct ConversaDaPasta {
    pub sessao: SessaoRecente,
    /// A subpasta onde a conversa foi feita, relativa à pasta pedida, com "/" ("" na própria pasta).
    pub relativo: String,
    /// Os pedidos do usuário no trecho lido do transcript (para a busca).
    pub pedidos: Vec<String>,
}

/// O que já foi lido de cada transcript: (data, tamanho, metadados, pedidos).
#[derive(Default)]
pub struct CachePasta {
    metas: HashMap<PathBuf, (i64, u64, Meta, Vec<String>)>,
    /// Quantos transcripts foram lidos de verdade (os testes conferem o cache).
    pub lidos: usize,
}

/// Acima disto o cache fica só com os da última listagem.
const CACHE_MAX: usize = 20_000;

/// O resultado de [`listar`]: as conversas e se vieram todas (com `limite`, só as mais recentes pela data do arquivo).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listagem {
    pub conversas: Vec<ConversaDaPasta>,
    pub completa: bool,
}

fn mtime_ms(m: &std::fs::Metadata) -> i64 {
    m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// O caminho para comparar: barras "/", sem a do fim; no Windows, sem diferença de maiúsculas.
fn normalizar(p: &str) -> String {
    let s = p.trim().replace('\\', "/");
    let s = s.trim_end_matches('/');
    if cfg!(windows) { s.to_lowercase() } else { s.to_string() }
}

/// `cwd` relativo a `pasta`: `Some("")` na própria pasta, `Some("a/b")` numa subpasta, `None` fora dela.
pub fn relativo(pasta: &str, cwd: &str) -> Option<String> {
    let (p, c) = (normalizar(pasta), normalizar(cwd));
    if c == p {
        return Some(String::new());
    }
    let resto = c.strip_prefix(&p)?.strip_prefix('/')?;
    // o pedaço com as maiúsculas de verdade (o normalizado só serve para comparar)
    let original = cwd.trim().replace('\\', "/");
    let original = original.trim_end_matches('/');
    Some(if original.len() == c.len() { original[original.len() - resto.len()..].to_string() } else { resto.to_string() })
}

/// As conversas da pasta e das subpastas dela em todas as contas (id, pasta da conta), da atividade mais recente para a
/// mais antiga. `limite`: lê só os `n` transcripts mais recentes (pela data do arquivo), para mostrar logo; o resto
/// vem numa segunda chamada, que reaproveita o cache.
pub fn listar(cache: &mut CachePasta, contas: &[(String, PathBuf)], agentes: &[AgentInfo], pasta: &str, limite: Option<usize>) -> Listagem {
    let enc = crate::watcher::encode_cwd(pasta.trim()).to_ascii_lowercase();
    let prefixo = if enc.ends_with('-') { enc.clone() } else { format!("{enc}-") };
    // (conta, sessão, pasta em projects/, transcript, data, tamanho, é a pasta exata)
    let mut cands = Vec::new();
    for (conta, dir) in contas {
        let Ok(rd) = std::fs::read_dir(dir.join("projects")) else { continue };
        for d in rd.flatten() {
            let nome = d.file_name().to_string_lossy().to_string();
            let l = nome.to_ascii_lowercase();
            let exata = l == enc;
            if !exata && !l.starts_with(&prefixo) {
                continue;
            }
            if !d.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let Ok(arqs) = std::fs::read_dir(d.path()) else { continue };
            for a in arqs.flatten() {
                let arq = a.file_name().to_string_lossy().to_string();
                let Some(sessao) = arq.strip_suffix(".jsonl") else { continue };
                if !eh_id_de_sessao(sessao) {
                    continue;
                }
                let Ok(m) = a.metadata() else { continue };
                if !m.is_file() || m.len() == 0 {
                    continue;
                }
                cands.push((conta.clone(), sessao.to_string(), nome.clone(), a.path(), mtime_ms(&m), m.len(), exata));
            }
        }
    }
    cands.sort_by_key(|c| std::cmp::Reverse(c.4));
    let total = cands.len();
    let limite = limite.unwrap_or(usize::MAX);
    // o limite conta só as que entram: as de uma pasta irmã ("meu proj-irma" tem o mesmo começo em `projects/`) e as
    // sem data são lidas e descartadas sem ocupar lugar
    let mut olhados = 0;
    let mut vistos = HashSet::new();
    let mut out = Vec::new();
    for (conta, sessao, project_dir, caminho, mt, tam, exata) in cands {
        if out.len() >= limite {
            break;
        }
        olhados += 1;
        vistos.insert(caminho.clone());
        let (meta, pedidos) = match cache.metas.get(&caminho) {
            Some((m, t, meta, pedidos)) if *m == mt && *t == tam => (meta.clone(), pedidos.clone()),
            _ => {
                let (meta, pedidos) = ler_meta_e_pedidos(&caminho, tam).unwrap_or_default();
                cache.lidos += 1;
                cache.metas.insert(caminho.clone(), (mt, tam, meta.clone(), pedidos.clone()));
                (meta, pedidos)
            }
        };
        // o cwd do transcript decide; sem ele, só a pasta exata
        let rel = match meta.project.as_deref() {
            Some(cwd) => relativo(pasta, cwd),
            None if exata => Some(String::new()),
            None => None,
        };
        let Some(rel) = rel else { continue };
        let agente = agente_aberto(agentes, &conta, &sessao);
        if agente.is_none() && meta.first_at.is_none() && meta.last_at.is_none() {
            continue;
        }
        let sessao = SessaoRecente { account: conta, session_id: sessao, project_dir, project: meta.project, title: meta.title, first_at: meta.first_at, last_at: meta.last_at.unwrap_or(mt), size: tam, agent_id: agente, caminho };
        out.push(ConversaDaPasta { sessao, relativo: rel, pedidos });
    }
    out.sort_by_key(|c| std::cmp::Reverse(c.sessao.last_at));
    if cache.metas.len() > CACHE_MAX {
        cache.metas.retain(|p, _| vistos.contains(p));
    }
    Listagem { conversas: out, completa: olhados == total }
}

#[cfg(test)]
mod testes {
    use super::*;

    const A: &str = "0e1f2a3b-4c5d-6e7f-8091-a2b3c4d5e6f7";
    const B: &str = "1e1f2a3b-4c5d-6e7f-8091-a2b3c4d5e6f7";
    const C: &str = "2e1f2a3b-4c5d-6e7f-8091-a2b3c4d5e6f7";
    const D: &str = "3e1f2a3b-4c5d-6e7f-8091-a2b3c4d5e6f7";
    const E: &str = "4e1f2a3b-4c5d-6e7f-8091-a2b3c4d5e6f7";

    /// Um transcript falso: o pedido, a hora e, se tiver, o título que o Claude deu.
    fn transcript(conta: &std::path::Path, cwd: &str, sessao: &str, pedido: &str, hora: &str, titulo: Option<&str>) {
        let dir = conta.join("projects").join(crate::watcher::encode_cwd(cwd));
        std::fs::create_dir_all(&dir).unwrap();
        let u = serde_json::json!({"type":"user","message":{"role":"user","content":pedido},"uuid":format!("u-{sessao}"),"timestamp":format!("2026-11-30T{hora}:00.000Z"),"cwd":cwd,"sessionId":sessao});
        let mut s = format!("{u}\n");
        if let Some(t) = titulo {
            s.push_str(&format!("{}\n", serde_json::json!({"type":"ai-title","aiTitle":t})));
        }
        std::fs::write(dir.join(format!("{sessao}.jsonl")), s).unwrap();
    }

    #[test]
    fn relativo_a_pasta() {
        assert_eq!(relativo("/home/x/proj", "/home/x/proj").as_deref(), Some(""));
        assert_eq!(relativo("/home/x/proj/", "/home/x/proj/web/app").as_deref(), Some("web/app"));
        assert_eq!(relativo("/home/x/proj", "/home/x/proj-irma"), None);
        assert_eq!(relativo("/home/x/proj", "/home/x"), None);
        assert_eq!(relativo(r"C:\x\Proj", r"C:\x\Proj\Sub").as_deref(), Some("Sub"));
    }

    #[test]
    fn lista_a_pasta_e_as_subpastas_da_mais_recente_e_usa_o_cache() {
        // o ~/.claude falso de duas contas, numa pasta temporária
        let tmp = std::env::temp_dir().join(format!("escritorio-rs-hist-pasta-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let (c1, c2) = (tmp.join("conta1"), tmp.join("conta2"));
        let raiz = if cfg!(windows) { r"C:\falso\meu proj" } else { "/falso/meu proj" };
        let sub = if cfg!(windows) { r"C:\falso\meu proj\web" } else { "/falso/meu proj/web" };
        let irma = if cfg!(windows) { r"C:\falso\meu proj-irma" } else { "/falso/meu proj-irma" };
        let outra = if cfg!(windows) { r"C:\falso\outra" } else { "/falso/outra" };
        transcript(&c1, raiz, A, "arrumar o login", "10:00", Some("Arrumar o login"));
        transcript(&c1, sub, B, "trocar a cor do botão", "12:00", None);
        transcript(&c2, raiz, C, "escrever os testes", "11:00", None);
        transcript(&c1, irma, D, "nada a ver", "13:00", None);
        transcript(&c1, outra, E, "outra pasta", "14:00", None);
        let contas = vec![("c1".to_string(), c1.clone()), ("c2".to_string(), c2.clone())];
        let mut cache = CachePasta::default();
        let l = listar(&mut cache, &contas, &[], raiz, None);
        assert!(l.completa);
        let ids: Vec<&str> = l.conversas.iter().map(|c| c.sessao.session_id.as_str()).collect();
        // a mais recente primeiro; a irmã ("meu proj-irma") e a outra pasta ficam de fora
        assert_eq!(ids, vec![B, C, A]);
        assert_eq!(l.conversas[0].relativo, "web");
        assert_eq!(l.conversas[0].sessao.account, "c1");
        assert_eq!(l.conversas[1].sessao.account, "c2");
        assert_eq!(l.conversas[2].relativo, "");
        assert_eq!(l.conversas[2].sessao.title.as_deref(), Some("Arrumar o login"));
        // sem título: o primeiro pedido; os pedidos vão para a busca
        assert_eq!(l.conversas[0].sessao.title.as_deref(), Some("trocar a cor do botão"));
        assert_eq!(l.conversas[1].pedidos, vec!["escrever os testes".to_string()]);
        assert_eq!(cache.lidos, 4);
        // de novo, sem nada mudado: nada é relido
        assert_eq!(listar(&mut cache, &contas, &[], raiz, None), l);
        assert_eq!(cache.lidos, 4);
        // um transcript mudou: só ele é relido
        transcript(&c2, raiz, C, "escrever os testes de novo e mais", "15:00", None);
        let l2 = listar(&mut cache, &contas, &[], raiz, None);
        assert_eq!(cache.lidos, 5);
        assert_eq!(l2.conversas[0].sessao.session_id, C);
        // a subpasta sozinha: só a dela
        let s = listar(&mut cache, &contas, &[], sub, None);
        assert_eq!(s.conversas.iter().map(|c| c.sessao.session_id.as_str()).collect::<Vec<_>>(), vec![B]);
        assert_eq!(s.conversas[0].relativo, "");
        // com limite: as primeiras, e avisa que falta
        let p = listar(&mut CachePasta::default(), &contas, &[], raiz, Some(1));
        assert!(!p.completa);
        assert_eq!(p.conversas.len(), 1);
        // a da pasta irmã é a mais nova: lida e descartada, sem ocupar o lugar da única pedida
        let arq_d = c1.join("projects").join(crate::watcher::encode_cwd(irma)).join(format!("{D}.jsonl"));
        let depois = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
        std::fs::File::options().write(true).open(&arq_d).unwrap().set_modified(depois).unwrap();
        let p = listar(&mut CachePasta::default(), &contas, &[], raiz, Some(1));
        assert_eq!(p.conversas.len(), 1);
        assert_ne!(p.conversas[0].sessao.session_id, D);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
