//! Os projetos vazios da barra lateral: um contêiner só com nome, sem pasta, sessão nem IDE, que junta projetos (as salas
//! do código, de pastas em qualquer lugar do disco). Ficam em `<dados>/projetos-vazios.json`, ao lado do
//! `interface.json`: `{"projetosVazios": [{"id", "nome", "salas": [<id da sala>…]}]}`, gravado atômico e sem tocar
//! nas outras chaves. Aqui o arquivo e a árvore (funções puras, testadas aqui); a tela em `principal/vazios.rs`.

use crate::modelo::{self, Filtro, SalaArvore};
use nucleo::tipos::OfficeSnapshot;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// O arquivo, na pasta de dados (a mesma do `interface.json`).
pub const ARQUIVO: &str = "projetos-vazios.json";
/// O nome mais comprido (o mesmo do nome de um projeto).
pub const NOME_MAX: usize = 40;
/// O grupo fixo no fim da barra lateral ("Guardados"), para esconder projetos: criado quando o primeiro projeto é
/// arrastado para lá, recolhido; não se renomeia, não se remove e não muda de lugar.
pub const GUARDADOS: &str = "guardados";
const CHAVE: &str = "projetosVazios";

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Vazio {
    pub id: String,
    pub nome: String,
    /// Os ids das salas (os caminhos normalizados) postas nele, na ordem em que entraram.
    #[serde(default)]
    pub salas: Vec<String>,
}

/// Lê os projetos vazios; sem arquivo (ou ilegível), nenhum. Um a um: o que esta versão não entende fica de fora sem
/// levar os outros; uma sala em dois fica só no primeiro.
pub fn ler(arq: &Path) -> Vec<Vazio> {
    let v: serde_json::Value = std::fs::read_to_string(arq).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let mut vistas: HashSet<String> = HashSet::new();
    let mut ids: HashSet<String> = HashSet::new();
    let mut r = Vec::new();
    for x in v.get(CHAVE).and_then(|x| x.as_array()).into_iter().flatten() {
        let Ok(mut vz) = serde_json::from_value::<Vazio>(x.clone()) else { continue };
        if vz.id.is_empty() || !ids.insert(vz.id.clone()) {
            continue;
        }
        vz.salas.retain(|s| !s.is_empty() && vistas.insert(s.clone()));
        r.push(vz);
    }
    r
}

/// Grava a lista (arquivo temporário e troca, como o `interface.json`), com as outras chaves do arquivo como estavam.
/// Um arquivo que não dá para ler fica guardado ao lado (`.ilegivel`) antes de ser trocado.
pub fn gravar(arq: &Path, vazios: &[Vazio]) -> std::io::Result<()> {
    if let Some(d) = arq.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut v = serde_json::Map::new();
    if let Ok(texto) = std::fs::read_to_string(arq) {
        match serde_json::from_str::<serde_json::Value>(&texto) {
            Ok(serde_json::Value::Object(o)) => v = o,
            _ => {
                let _ = std::fs::write(com_sufixo(arq, ".ilegivel"), texto);
            }
        }
    }
    v.insert(CHAVE.into(), serde_json::to_value(vazios).unwrap_or_default());
    let tmp = com_sufixo(arq, ".tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&serde_json::Value::Object(v)).unwrap_or_default())?;
    std::fs::rename(&tmp, arq)
}

fn com_sufixo(arq: &Path, sufixo: &str) -> PathBuf {
    let mut s = arq.as_os_str().to_owned();
    s.push(sufixo);
    PathBuf::from(s)
}

/// Cria um projeto vazio no fim da lista; devolve o id (`vazio:<ms>`, sem repetir). O nome sem espaços sobrando e
/// cortado no máximo; vazio, nada é criado.
pub fn criar(vazios: &mut Vec<Vazio>, nome: &str, agora_ms: i64) -> Option<String> {
    let nome = limpar_nome(nome);
    if nome.is_empty() {
        return None;
    }
    let mut n = agora_ms;
    while vazios.iter().any(|v| v.id == format!("vazio:{n}")) {
        n += 1;
    }
    let id = format!("vazio:{n}");
    vazios.push(Vazio { id: id.clone(), nome, salas: Vec::new() });
    Some(id)
}

/// O nome como fica guardado: os espaços juntados e no máximo [`NOME_MAX`] letras.
pub fn limpar_nome(nome: &str) -> String {
    nome.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(NOME_MAX).collect()
}

/// Renomeia; falso se o nome fica vazio ou o projeto vazio não existe.
pub fn renomear(vazios: &mut [Vazio], id: &str, nome: &str) -> bool {
    let nome = limpar_nome(nome);
    match vazios.iter_mut().find(|v| v.id == id) {
        Some(v) if !nome.is_empty() => {
            v.nome = nome;
            true
        }
        _ => false,
    }
}

/// Tira o projeto vazio da lista; os de dentro voltam ao primeiro nível (nada é apagado). Devolve o que saiu.
/// O nome que aparece: o dos Guardados no idioma ativo; o dos outros, o que o usuário deu.
pub fn nome_visivel(id: &str, nome: &str) -> String {
    if id == GUARDADOS { traducao::tr!("Guardados").to_string() } else { nome.to_string() }
}

pub fn remover(vazios: &mut Vec<Vazio>, id: &str) -> Option<Vazio> {
    let i = vazios.iter().position(|v| v.id == id)?;
    Some(vazios.remove(i))
}

/// Põe a sala no projeto vazio `para` (no fim dele), tirando-a de onde estava; `None` só tira. Falso se nada mudou.
pub fn mover_sala(vazios: &mut [Vazio], sala: &str, para: Option<&str>) -> bool {
    if para.is_some_and(|p| !vazios.iter().any(|v| v.id == p)) {
        return false;
    }
    if para.is_some_and(|p| vazio_membro(vazios, sala).is_some_and(|v| v.id == p)) {
        return false;
    }
    let mut mudou = false;
    for v in vazios.iter_mut() {
        let antes = v.salas.len();
        v.salas.retain(|s| s != sala);
        mudou |= v.salas.len() != antes;
    }
    if let Some(v) = para.and_then(|p| vazios.iter_mut().find(|v| v.id == p)) {
        v.salas.push(sala.to_string());
        mudou = true;
    }
    mudou
}

/// O projeto vazio onde a sala foi posta (`None`: em nenhum; a sala pode estar dentro de um por estar dentro da pasta
/// de outra que foi, veja [`vazio_onde_aparece`]).
pub fn vazio_membro<'a>(vazios: &'a [Vazio], sala: &str) -> Option<&'a Vazio> {
    vazios.iter().find(|v| v.salas.iter().any(|s| s == sala))
}

/// As salas que ficam separadas da mãe pela pasta: as `soltas` ("Mostrar como projeto separado") e as postas num
/// projeto vazio em que a mãe não está. A sala posta num projeto vazio fica dentro da mãe pela pasta só se a primeira
/// das de cima que foi posta num vazio está no mesmo (assim ela continua com os subprojetos por pasta dela dentro).
pub fn soltas_efetivas(snap: &OfficeSnapshot, casa: Option<&str>, soltas: &HashSet<String>, vazios: &[Vazio]) -> HashSet<String> {
    let maes = modelo::maes(snap, casa, soltas);
    let membro: HashMap<&str, &str> = vazios.iter().flat_map(|v| v.salas.iter().map(move |s| (s.as_str(), v.id.as_str()))).collect();
    let mut r = soltas.clone();
    for (&sala, &vazio) in &membro {
        if !maes.contains_key(sala) {
            continue;
        }
        let mut id = sala;
        let mut acima = None;
        for _ in 0..maes.len() {
            let Some(m) = maes.get(id) else { break };
            if let Some(&w) = membro.get(m.as_str()) {
                acima = Some(w);
                break;
            }
            id = m;
        }
        if acima != Some(vazio) {
            r.insert(sala.to_string());
        }
    }
    r
}

/// O projeto vazio dentro do qual a sala aparece na barra lateral (o da sala de cima de todas, pela pasta).
pub fn vazio_onde_aparece(snap: &OfficeSnapshot, sala: &str, casa: Option<&str>, soltas: &HashSet<String>, vazios: &[Vazio]) -> Option<String> {
    let ef = soltas_efetivas(snap, casa, soltas, vazios);
    let topo = modelo::maes_da_sala(snap, sala, casa, &ef).pop().unwrap_or_else(|| sala.to_string());
    vazio_membro(vazios, &topo).map(|v| v.id.clone())
}

/// As salas-mães (pela pasta) que ficam acima da sala na barra lateral, contando os projetos vazios.
pub fn maes_na_lateral(snap: &OfficeSnapshot, sala: &str, casa: Option<&str>, soltas: &HashSet<String>, vazios: &[Vazio]) -> Vec<String> {
    modelo::maes_da_sala(snap, sala, casa, &soltas_efetivas(snap, casa, soltas, vazios))
}

/// Um projeto vazio na barra lateral, com os projetos de dentro (cada um com os subprojetos dele).
#[derive(Clone, Debug)]
pub struct VazioArvore {
    pub id: String,
    pub nome: String,
    pub filhos: Vec<SalaArvore>,
}

impl VazioArvore {
    /// Os agentes presentes em todos os de dentro.
    pub fn presentes(&self) -> usize {
        self.filhos.iter().map(SalaArvore::presentes_com_filhos).sum()
    }

    /// Alguém precisando de você em algum dos de dentro.
    pub fn alguem_esperando(&self) -> bool {
        self.filhos.iter().any(SalaArvore::alguem_esperando)
    }
}

#[derive(Clone, Debug)]
pub enum ItemLateral {
    Sala(SalaArvore),
    Vazio(VazioArvore),
}

/// O primeiro nível da barra lateral: os projetos vazios (na ordem em que foram criados, com os projetos postos neles
/// na ordem das vagas) e depois as salas de fora, em árvore pela pasta como em [`modelo::arvore_de_salas`]. Buscando,
/// a lista fica plana, só de salas, e o caminho de cada uma começa pelo projeto vazio ("Clientes / Loja").
pub fn itens_da_lateral(snap: &OfficeSnapshot, filtro: &Filtro, casa: Option<&str>, soltas: &HashSet<String>, vazios: &[Vazio]) -> Vec<ItemLateral> {
    let ef = soltas_efetivas(snap, casa, soltas, vazios);
    let arvore = modelo::arvore_de_salas(snap, filtro, casa, &ef);
    let filtrando = !filtro.consulta.trim().is_empty() || !filtro.contas_ocultas.is_empty();
    if filtrando {
        let maes = modelo::maes(snap, casa, &ef);
        return arvore
            .into_iter()
            .map(|mut s| {
                let mut topo = s.grupo.sala.id.as_str();
                for _ in 0..maes.len() {
                    let Some(m) = maes.get(topo) else { break };
                    topo = m;
                }
                if let Some(v) = vazio_membro(vazios, topo) {
                    s.acima.insert(0, nome_visivel(&v.id, &v.nome));
                }
                ItemLateral::Sala(s)
            })
            .collect();
    }
    let mut dentro: HashMap<&str, Vec<SalaArvore>> = HashMap::new();
    let mut fora = Vec::new();
    for s in arvore {
        match vazio_membro(vazios, &s.grupo.sala.id) {
            Some(v) => dentro.entry(v.id.as_str()).or_default().push(s),
            None => fora.push(ItemLateral::Sala(s)),
        }
    }
    let mut arvore_de = |v: &Vazio| ItemLateral::Vazio(VazioArvore { id: v.id.clone(), nome: nome_visivel(&v.id, &v.nome), filhos: dentro.remove(v.id.as_str()).unwrap_or_default() });
    let mut r: Vec<ItemLateral> = vazios.iter().filter(|v| v.id != GUARDADOS).map(&mut arvore_de).collect();
    r.extend(fora);
    // os Guardados embaixo de tudo
    if let Some(g) = vazios.iter().find(|v| v.id == GUARDADOS) {
        r.push(arvore_de(g));
    }
    r
}

#[cfg(test)]
mod testes {
    use super::*;
    use nucleo::tipos::AgentStatus;

    fn snap_com(salas: &[(&str, &str)], agentes: &[(&str, &str, AgentStatus)]) -> OfficeSnapshot {
        let mut s: OfficeSnapshot = serde_json::from_value(serde_json::json!({ "meta": {} })).unwrap();
        for (i, (id, path)) in salas.iter().enumerate() {
            let nome = path.rsplit(['/', '\\']).next().unwrap_or(path);
            s.rooms.push(serde_json::from_value(serde_json::json!({ "id": id, "name": nome, "path": path, "slot": i, "account": null })).unwrap());
        }
        for (id, sala, st) in agentes {
            s.agents.push(
                serde_json::from_value(serde_json::json!({
                    "id": id, "kind": "main", "roomId": sala, "name": format!("Conversa {id}"), "look": "f", "role": "Agente principal",
                    "sessionId": id, "account": "acc", "status": st, "statusSince": 0, "startedAt": 0, "lastEventAt": 0,
                    "recent": [], "tasks": [], "stats": { "toolCalls": 0, "tokensIn": 0, "tokensOut": 0, "subagents": 0 }, "seed": 1
                }))
                .unwrap(),
            );
        }
        s
    }

    fn arv(v: &[SalaArvore]) -> String {
        v.iter()
            .map(|s| if s.filhos.is_empty() { s.grupo.sala.id.clone() } else { format!("{}[{}]", s.grupo.sala.id, arv(&s.filhos)) })
            .collect::<Vec<_>>()
            .join(",")
    }

    fn nomes(itens: &[ItemLateral]) -> Vec<String> {
        itens
            .iter()
            .map(|i| match i {
                ItemLateral::Sala(s) => arv(std::slice::from_ref(s)),
                ItemLateral::Vazio(v) => format!("<{}>{{{}}}", v.nome, arv(&v.filhos)),
            })
            .collect()
    }

    fn vazio(id: &str, nome: &str, salas: &[&str]) -> Vazio {
        Vazio { id: id.into(), nome: nome.into(), salas: salas.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn vazios_primeiro_com_os_projetos_de_dentro_e_os_subprojetos_por_pasta() {
        // Loja (com Loja/api dentro pela pasta) e Site, de pastas longe uma da outra, no "Clientes"; Outro fora
        let snap = snap_com(
            &[("outro", "/x/Outro"), ("loja", "/a/Loja"), ("api", "/a/Loja/api"), ("site", "/b/c/Site")],
            &[("a1", "api", AgentStatus::Waiting), ("a2", "site", AgentStatus::Idle), ("a3", "outro", AgentStatus::Idle)],
        );
        let soltas = HashSet::new();
        let vz = vec![vazio("vazio:1", "Clientes", &["site", "loja"]), vazio("vazio:2", "Vazio", &[])];
        let itens = itens_da_lateral(&snap, &Filtro::default(), None, &soltas, &vz);
        // os de dentro na ordem das vagas (não na de entrada); o vazio sem nada também aparece
        assert_eq!(nomes(&itens), ["<Clientes>{loja[api],site}", "<Vazio>{}", "outro"]);
        let ItemLateral::Vazio(c) = &itens[0] else { panic!() };
        assert_eq!(c.presentes(), 2);
        assert!(c.alguem_esperando(), "o a1, no subprojeto api da Loja, espera você");
        let ItemLateral::Vazio(v) = &itens[1] else { panic!() };
        assert!(!v.alguem_esperando() && v.presentes() == 0);
        assert_eq!(vazio_onde_aparece(&snap, "api", None, &soltas, &vz).as_deref(), Some("vazio:1"));
        assert_eq!(vazio_onde_aparece(&snap, "outro", None, &soltas, &vz), None);
        assert_eq!(maes_na_lateral(&snap, "api", None, &soltas, &vz), ["loja"]);
    }

    #[test]
    fn subprojeto_posto_num_vazio_sai_da_mae_mas_fica_se_a_mae_esta_no_mesmo() {
        let snap = snap_com(&[("m", "/p/Modelos"), ("3d", "/p/Modelos/3D"), ("pecas", "/p/Modelos/3D/pecas"), ("2d", "/p/Modelos/2D")], &[]);
        let soltas = HashSet::new();
        // o 3D (com o peças dentro, pela pasta) posto no "Arte": sai do Modelos
        let vz = vec![vazio("vazio:1", "Arte", &["3d"])];
        assert_eq!(nomes(&itens_da_lateral(&snap, &Filtro::default(), None, &soltas, &vz)), ["<Arte>{3d[pecas]}", "m[2d]"]);
        assert!(soltas_efetivas(&snap, None, &soltas, &vz).contains("3d"));
        // o Modelos e o 3D no mesmo: o 3D continua dentro do Modelos
        let vz = vec![vazio("vazio:1", "Arte", &["3d", "m"])];
        assert_eq!(nomes(&itens_da_lateral(&snap, &Filtro::default(), None, &soltas, &vz)), ["<Arte>{m[3d[pecas],2d]}"]);
        // o Modelos num, o 3D noutro: cada um no seu
        let vz = vec![vazio("vazio:1", "Arte", &["m"]), vazio("vazio:2", "3D", &["3d"])];
        assert_eq!(nomes(&itens_da_lateral(&snap, &Filtro::default(), None, &soltas, &vz)), ["<Arte>{m[2d]}", "<3D>{3d[pecas]}"]);
    }

    #[test]
    fn busca_plana_com_o_caminho_comecando_pelo_vazio() {
        let snap = snap_com(&[("loja", "/a/Loja"), ("api", "/a/Loja/api"), ("o", "/x/Outro")], &[("a1", "api", AgentStatus::Idle)]);
        let vz = vec![vazio("vazio:1", "Clientes", &["loja"])];
        let busca = |q: &str| itens_da_lateral(&snap, &Filtro { consulta: q.into(), ..Default::default() }, None, &HashSet::new(), &vz);
        let r = busca("api");
        assert_eq!(nomes(&r), ["api"]);
        let ItemLateral::Sala(s) = &r[0] else { panic!() };
        assert_eq!(s.acima, ["Clientes", "Loja"]);
        let r = busca("loja");
        let ItemLateral::Sala(s) = &r[0] else { panic!() };
        assert_eq!((s.grupo.sala.id.as_str(), s.acima.clone()), ("loja", vec!["Clientes".to_string()]));
        let r = busca("outro");
        let ItemLateral::Sala(s) = &r[0] else { panic!() };
        assert!(s.acima.is_empty());
    }

    #[test]
    fn criar_renomear_mover_e_remover() {
        let mut v = Vec::new();
        assert_eq!(criar(&mut v, "   ", 5), None);
        let a = criar(&mut v, "  Clientes   antigos ", 5).unwrap();
        let b = criar(&mut v, "Pessoais", 5).unwrap();
        assert_ne!(a, b, "o mesmo instante não repete o id");
        assert_eq!(v[0].nome, "Clientes antigos");
        assert!(renomear(&mut v, &b, "Meus"));
        assert!(!renomear(&mut v, &b, " "));
        assert_eq!(v[1].nome, "Meus");
        assert!(criar(&mut v, &"x".repeat(80), 1).is_some());
        assert_eq!(v[2].nome.chars().count(), NOME_MAX);
        assert!(mover_sala(&mut v, "/s", Some(&a)));
        assert!(!mover_sala(&mut v, "/s", Some(&a)), "já está nele");
        assert!(mover_sala(&mut v, "/s", Some(&b)));
        assert_eq!((v[0].salas.len(), v[1].salas.clone()), (0, vec!["/s".to_string()]));
        assert!(!mover_sala(&mut v, "/s", Some("vazio:nao-existe")));
        assert!(mover_sala(&mut v, "/s", None));
        assert!(vazio_membro(&v, "/s").is_none());
        mover_sala(&mut v, "/t", Some(&a));
        let saiu = remover(&mut v, &a).unwrap();
        assert_eq!(saiu.salas, ["/t"]);
        assert!(vazio_membro(&v, "/t").is_none(), "os de dentro voltam ao primeiro nível");
    }

    #[test]
    fn guardado_e_lido_de_volta_sem_tocar_nas_outras_chaves() {
        let dir = tempfile::tempdir().unwrap();
        let arq = dir.path().join("dados").join(ARQUIVO);
        assert!(ler(&arq).is_empty(), "sem arquivo, nenhum");
        let mut v = Vec::new();
        let id = criar(&mut v, "Clientes", 7).unwrap();
        mover_sala(&mut v, r"C:\Projetos\Loja", Some(&id));
        gravar(&arq, &v).unwrap();
        assert_eq!(ler(&arq), v);
        assert!(!com_sufixo(&arq, ".tmp").exists());
        // uma chave que esta versão não conhece fica; um item estragado não leva os outros; sala repetida fica no primeiro
        std::fs::write(
            &arq,
            r#"{"outra": 1, "projetosVazios": [{"id": "vazio:1", "nome": "A", "salas": ["/s"]}, {"nome": "sem id"}, 3, {"id": "vazio:2", "nome": "B", "salas": ["/s", "/t"]}]}"#,
        )
        .unwrap();
        let lidos = ler(&arq);
        assert_eq!(lidos, vec![vazio("vazio:1", "A", &["/s"]), vazio("vazio:2", "B", &["/t"])]);
        gravar(&arq, &lidos).unwrap();
        let bruto: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&arq).unwrap()).unwrap();
        assert_eq!(bruto["outra"], 1);
        assert_eq!(bruto["projetosVazios"].as_array().unwrap().len(), 2);
        // ilegível: lido como nenhum e guardado ao lado antes de ser trocado
        std::fs::write(&arq, "{ quebrado").unwrap();
        assert!(ler(&arq).is_empty());
        gravar(&arq, &lidos).unwrap();
        assert_eq!(std::fs::read_to_string(com_sufixo(&arq, ".ilegivel")).unwrap(), "{ quebrado");
        assert_eq!(ler(&arq), lidos);
    }
}
