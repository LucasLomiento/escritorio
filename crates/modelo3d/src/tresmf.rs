//! 3MF: um zip com o modelo em XML (`3D/3dmodel.model`, ou o que o `_rels/.rels` apontar). Lê as malhas
//! (`<vertices>`/`<triangles>`), os componentes e os itens do `<build>` com as transformações, os arquivos de objeto à
//! parte da extensão de produção (`p:path`, como o Bambu Studio e o Orca gravam; lidos em paralelo) e as cores:
//! `basematerials` e `colorgroup` do padrão e, nos arquivos do Bambu/Orca, o filamento de cada objeto/peça e a pintura
//! por triângulo (`paint_color`).

use crate::zip::{self, Entrada, Fonte};
use crate::{Contador, Malha, Progresso, MAX_TRIANGULOS, SEM_COR};
use quick_xml::events::{BytesStart, Event};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// Matriz 4×3 do 3MF (o ponto é vetor-linha: `[x y z 1] · M`), na ordem do atributo `transform`.
pub type Transf = [f32; 12];
pub const IDENTIDADE: Transf = [1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.];

pub fn aplicar(t: &Transf, p: [f32; 3]) -> [f32; 3] {
    [
        p[0] * t[0] + p[1] * t[3] + p[2] * t[6] + t[9],
        p[0] * t[1] + p[1] * t[4] + p[2] * t[7] + t[10],
        p[0] * t[2] + p[1] * t[5] + p[2] * t[8] + t[11],
    ]
}

/// `a` e depois `b` (o componente dentro do objeto: `compor(componente, item)`).
pub fn compor(a: &Transf, b: &Transf) -> Transf {
    let mut r = [0f32; 12];
    for i in 0..4 {
        for j in 0..3 {
            let mut s = if i == 3 { b[9 + j] } else { 0. };
            for k in 0..3 {
                s += a[i * 3 + k] * b[k * 3 + j];
            }
            r[i * 3 + j] = s;
        }
    }
    r
}

fn ler_transf(s: &[u8]) -> Option<Transf> {
    let s = std::str::from_utf8(s).ok()?;
    let v: Vec<f32> = s.split_ascii_whitespace().map(|x| x.parse().ok()).collect::<Option<_>>()?;
    let t: Transf = v.try_into().ok()?;
    t.iter().all(|x| x.is_finite()).then_some(t)
}

/// `#RRGGBB` ou `#RRGGBBAA` (o alfa é ignorado).
pub fn ler_cor(s: &[u8]) -> Option<[u8; 3]> {
    let s = std::str::from_utf8(s).ok()?.trim().strip_prefix('#')?;
    if s.len() != 6 && s.len() != 8 {
        return None;
    }
    let d = |i: usize| u8::from_str_radix(s.get(i..i + 2)?, 16).ok();
    Some([d(0)?, d(2)?, d(4)?])
}

#[derive(Clone, Debug)]
struct Item {
    id: u32,
    t: Transf,
    /// Outro arquivo do zip (extensão de produção), já normalizado.
    caminho: Option<String>,
}

#[derive(Default)]
struct Objeto {
    vertices: Vec<[f32; 3]>,
    triangulos: Vec<[u32; 3]>,
    /// Cor de cada triângulo na `paleta` do modelo (`SEM_COR`: nenhuma); vazio se nenhum tem cor.
    cor_tri: Vec<u16>,
    /// Pintura do Bambu/Orca: o filamento (1…) de cada triângulo, 0 sem pintura; vazio se nada foi pintado.
    pintura: Vec<u8>,
    componentes: Vec<Item>,
}

/// Um arquivo `.model` lido.
#[derive(Default)]
struct Modelo {
    /// Milímetros por unidade do arquivo.
    escala: f32,
    objetos: HashMap<u32, Objeto>,
    paleta: Vec<[u8; 3]>,
    itens: Vec<Item>,
    /// Parou no limite de triângulos.
    cortado: bool,
}

fn normalizar(c: &str) -> String {
    c.trim_start_matches('/').to_lowercase()
}

fn mm_por_unidade(u: &[u8]) -> f32 {
    match u {
        b"micron" => 0.001,
        b"centimeter" => 10.,
        b"inch" => 25.4,
        b"foot" => 304.8,
        b"meter" => 1000.,
        _ => 1.,
    }
}

fn num<T: std::str::FromStr>(v: &[u8]) -> Option<T> {
    std::str::from_utf8(v).ok()?.trim().parse().ok()
}

/// Estado da pintura do Bambu/Orca (`paint_color`): os dígitos hexadecimais lidos do fim para o começo formam uma
/// árvore de subdivisão do triângulo; cada folha tem um estado (0 = sem pintura, n = filamento n). Vale o estado que
/// cobre mais área.
pub fn estado_pintura(s: &[u8]) -> u8 {
    let mut it = s.iter().rev().filter_map(|c| (*c as char).to_digit(16));
    let mut pesos = [0f32; 20];
    fn no(it: &mut impl Iterator<Item = u32>, peso: f32, pesos: &mut [f32; 20], prof: u32) -> Option<()> {
        let c = it.next()?;
        let lados = c & 3;
        if lados == 0 {
            let st = if c >> 2 == 3 { it.next()? + 3 } else { c >> 2 };
            pesos[(st as usize).min(19)] += peso;
        } else {
            if prof > 12 {
                return None;
            }
            let filhos = lados + 1;
            for _ in 0..filhos {
                no(it, peso / filhos as f32, pesos, prof + 1)?;
            }
        }
        Some(())
    }
    let _ = no(&mut it, 1., &mut pesos, 0);
    let (i, p) = pesos.iter().enumerate().fold((0, 0f32), |(bi, bp), (i, &p)| if p > bp { (i, p) } else { (bi, bp) });
    if p > 0. { i as u8 } else { 0 }
}

/// O objeto sendo lido: id, objeto e a propriedade padrão dos triângulos (pid, pindex).
type Lendo = (u32, Objeto, Option<(u32, u32)>);

/// Lê um `.model`. `contagem` junta os triângulos de todos os arquivos (lidos em paralelo) para o limite.
fn ler_modelo<R: BufRead>(r: R, contagem: &AtomicUsize) -> Result<Modelo, String> {
    let mut xml = quick_xml::Reader::from_reader(r);
    let mut buf = Vec::with_capacity(4096);
    let mut m = Modelo { escala: 1., ..Default::default() };
    let mut grupos: HashMap<u32, Vec<u16>> = HashMap::new();
    let mut cores_idx: HashMap<[u8; 3], u16> = HashMap::new();
    let mut grupo: Option<(u32, Vec<u16>)> = None;
    // o objeto sendo lido: id, objeto, cor padrão dos triângulos (pid, pindex)
    let mut atual: Option<Lendo> = None;
    let mut tri_local = 0usize;
    let mut pintado = false;
    let mut colorido = false;
    let mut na_build = false;
    let paleta_de = |c: [u8; 3], paleta: &mut Vec<[u8; 3]>, idx: &mut HashMap<[u8; 3], u16>| -> u16 {
        *idx.entry(c).or_insert_with(|| {
            paleta.push(c);
            (paleta.len() - 1).min(SEM_COR as usize - 1) as u16
        })
    };
    loop {
        let ev = xml.read_event_into(&mut buf).map_err(|e| format!("XML inválido no 3MF: {e}"))?;
        let (e, vazio): (&BytesStart, bool) = match &ev {
            Event::Start(e) => (e, false),
            Event::Empty(e) => (e, true),
            Event::End(e) => {
                match e.local_name().as_ref() {
                    b"object" => {
                        if let Some((id, mut o, _)) = atual.take() {
                            if !colorido {
                                o.cor_tri = Vec::new();
                            }
                            if !pintado {
                                o.pintura = Vec::new();
                            }
                            m.objetos.insert(id, o);
                        }
                    }
                    b"basematerials" | b"colorgroup" => {
                        if let Some((id, v)) = grupo.take() {
                            grupos.insert(id, v);
                        }
                    }
                    b"build" => na_build = false,
                    _ => {}
                }
                buf.clear();
                continue;
            }
            Event::Eof => break,
            _ => {
                buf.clear();
                continue;
            }
        };
        let attrs = || atributos(e);
        match e.local_name().as_ref() {
            b"vertex" => {
                if let Some((_, o, _)) = atual.as_mut() {
                    let mut v = [0f32; 3];
                    for a in attrs() {
                        match a.key.local_name().as_ref() {
                            b"x" => v[0] = num(&a.value).unwrap_or(0.),
                            b"y" => v[1] = num(&a.value).unwrap_or(0.),
                            b"z" => v[2] = num(&a.value).unwrap_or(0.),
                            _ => {}
                        }
                    }
                    o.vertices.push(v);
                }
            }
            b"triangle" => {
                if let Some((_, o, padrao)) = atual.as_mut() {
                    let (mut t, mut pid, mut p1, mut pint) = ([u32::MAX; 3], None, None, 0u8);
                    for a in attrs() {
                        match a.key.local_name().as_ref() {
                            b"v1" => t[0] = num(&a.value).unwrap_or(u32::MAX),
                            b"v2" => t[1] = num(&a.value).unwrap_or(u32::MAX),
                            b"v3" => t[2] = num(&a.value).unwrap_or(u32::MAX),
                            b"pid" => pid = num::<u32>(&a.value),
                            b"p1" => p1 = num::<u32>(&a.value),
                            b"paint_color" => pint = estado_pintura(&a.value),
                            _ => {}
                        }
                    }
                    let n = o.vertices.len() as u32;
                    if t.iter().any(|&i| i >= n) {
                        // índice fora: o triângulo não é desenhado (o resto do arquivo pode estar bom)
                    } else {
                        o.triangulos.push(t);
                        let prop = match (pid, p1) {
                            (Some(g), Some(i)) => Some((g, i)),
                            (Some(g), None) => padrao.filter(|(pg, _)| *pg == g).or(Some((g, 0))),
                            (None, _) => *padrao,
                        };
                        let cor = prop.and_then(|(g, i)| grupos.get(&g)?.get(i as usize).copied()).unwrap_or(SEM_COR);
                        colorido |= cor != SEM_COR;
                        o.cor_tri.push(cor);
                        pintado |= pint != 0;
                        o.pintura.push(pint);
                        tri_local += 1;
                        if tri_local == 4096 {
                            tri_local = 0;
                            if contagem.fetch_add(4096, Ordering::Relaxed) + 4096 > MAX_TRIANGULOS {
                                m.cortado = true;
                            }
                        }
                    }
                }
            }
            b"object" => {
                let (mut id, mut pid, mut pindex) = (None, None, 0u32);
                for a in attrs() {
                    match a.key.local_name().as_ref() {
                        b"id" => id = num::<u32>(&a.value),
                        b"pid" => pid = num::<u32>(&a.value),
                        b"pindex" => pindex = num(&a.value).unwrap_or(0),
                        _ => {}
                    }
                }
                if let Some(id) = id {
                    colorido = false;
                    pintado = false;
                    if vazio {
                        m.objetos.insert(id, Objeto::default());
                    } else {
                        atual = Some((id, Objeto::default(), pid.map(|g| (g, pindex))));
                    }
                }
            }
            b"component" => {
                if let (Some((_, o, _)), Some(it)) = (atual.as_mut(), ler_item(attrs())) {
                    o.componentes.push(it);
                }
            }
            b"item" if na_build => {
                if let Some(it) = ler_item(attrs()) {
                    m.itens.push(it);
                }
            }
            b"build" => na_build = !vazio,
            b"basematerials" | b"colorgroup" => {
                let id = attrs().find(|a| a.key.local_name().as_ref() == b"id").and_then(|a| num::<u32>(&a.value));
                if let (Some(id), false) = (id, vazio) {
                    grupo = Some((id, Vec::new()));
                }
            }
            nome @ (b"base" | b"color") => {
                let chave: &[u8] = if nome == b"base" { b"displaycolor" } else { b"color" };
                if let Some((_, v)) = grupo.as_mut() {
                    let c = attrs().find(|a| a.key.local_name().as_ref() == chave).and_then(|a| ler_cor(&a.value));
                    v.push(c.map(|c| paleta_de(c, &mut m.paleta, &mut cores_idx)).unwrap_or(SEM_COR));
                }
            }
            b"model" => {
                if let Some(a) = attrs().find(|a| a.key.local_name().as_ref() == b"unit") {
                    m.escala = mm_por_unidade(&a.value);
                }
            }
            _ => {}
        }
        buf.clear();
        if m.cortado {
            // fecha o objeto com o que já veio e para
            if let Some((id, mut o, _)) = atual.take() {
                o.cor_tri.resize(o.triangulos.len(), SEM_COR);
                o.pintura.resize(o.triangulos.len(), 0);
                m.objetos.insert(id, o);
            }
            break;
        }
    }
    contagem.fetch_add(tri_local, Ordering::Relaxed);
    Ok(m)
}

/// Os atributos sem a checagem de repetidos (o XML de um 3MF grande tem milhões de elementos).
fn atributos<'a>(e: &'a BytesStart) -> impl Iterator<Item = quick_xml::events::attributes::Attribute<'a>> {
    let mut a = e.attributes();
    a.with_checks(false);
    a.filter_map(|a| a.ok())
}

fn ler_item<'a>(attrs: impl Iterator<Item = quick_xml::events::attributes::Attribute<'a>>) -> Option<Item> {
    let (mut id, mut t, mut caminho) = (None, IDENTIDADE, None);
    for a in attrs {
        match a.key.local_name().as_ref() {
            b"objectid" => id = num::<u32>(&a.value),
            b"transform" => t = ler_transf(&a.value).unwrap_or(IDENTIDADE),
            b"path" => caminho = std::str::from_utf8(&a.value).ok().map(normalizar),
            _ => {}
        }
    }
    Some(Item { id: id?, t, caminho })
}

/// O modelo principal, pelo `_rels/.rels` (o padrão é `3D/3dmodel.model`).
fn caminho_raiz(f: &Fonte, es: &[Entrada]) -> String {
    let padrao = "3d/3dmodel.model".to_string();
    let Some(rels) = zip::ler_tudo(f, es, "_rels/.rels", 1 << 20) else { return padrao };
    let mut xml = quick_xml::Reader::from_reader(rels.as_slice());
    let mut buf = Vec::new();
    while let Ok(ev) = xml.read_event_into(&mut buf) {
        match ev {
            Event::Empty(e) | Event::Start(e) if e.local_name().as_ref() == b"Relationship" => {
                let mut alvo = None;
                let mut eh_modelo = false;
                for a in atributos(&e) {
                    match a.key.local_name().as_ref() {
                        b"Target" => alvo = std::str::from_utf8(&a.value).ok().map(normalizar),
                        b"Type" => eh_modelo = a.value.ends_with(b"/3dmodel"),
                        _ => {}
                    }
                }
                if let (true, Some(a)) = (eh_modelo, alvo)
                    && zip::achar(es, &a).is_some()
                {
                    return a;
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    padrao
}

fn ler_parte(f: &Fonte, es: &[Entrada], nome: &str, p: &Progresso, contagem: &AtomicUsize) -> Result<Modelo, String> {
    let e = zip::achar(es, nome).ok_or_else(|| format!("o 3MF não tem {nome}"))?;
    let pp = p.clone();
    let r = zip::abrir_entrada(f.abrir().map_err(|e| e.to_string())?, e, move |r| Box::new(Contador::novo(r, &pp))).map_err(|e| e.to_string())?;
    ler_modelo(BufReader::with_capacity(1 << 17, r), contagem)
}

/// As cores do Bambu Studio / Orca: o filamento de cada objeto e de cada peça (`Metadata/model_settings.config`) e a
/// cor de cada filamento (`Metadata/project_settings.config`).
#[derive(Default)]
struct Bambu {
    filamentos: Vec<[u8; 3]>,
    objeto: HashMap<u32, u32>,
    parte: HashMap<(u32, u32), u32>,
}

impl Bambu {
    fn ler(f: &Fonte, es: &[Entrada]) -> Option<Bambu> {
        let proj = zip::ler_tudo(f, es, "Metadata/project_settings.config", 64 << 20)?;
        let filamentos = lista_de_cores(&String::from_utf8_lossy(&proj), "filament_colour");
        if filamentos.is_empty() {
            return None;
        }
        let mut b = Bambu { filamentos, ..Default::default() };
        if let Some(cfg) = zip::ler_tudo(f, es, "Metadata/model_settings.config", 64 << 20) {
            let mut xml = quick_xml::Reader::from_reader(cfg.as_slice());
            let mut buf = Vec::new();
            let (mut obj, mut parte) = (None::<u32>, None::<u32>);
            while let Ok(ev) = xml.read_event_into(&mut buf) {
                match &ev {
                    Event::Start(e) | Event::Empty(e) => {
                        let at = |k: &[u8]| atributos(e).find(|a| a.key.as_ref() == k).map(|a| a.value.into_owned());
                        match e.local_name().as_ref() {
                            b"object" => {
                                obj = at(b"id").and_then(|v| num(&v));
                                parte = None;
                            }
                            b"part" if matches!(ev, Event::Start(_)) => parte = at(b"id").and_then(|v| num(&v)),
                            b"metadata" if at(b"key").as_deref() == Some(&b"extruder"[..]) => {
                                if let (Some(o), Some(x)) = (obj, at(b"value").and_then(|v| num::<u32>(&v))) {
                                    match parte {
                                        Some(pt) => b.parte.insert((o, pt), x),
                                        None => b.objeto.insert(o, x),
                                    };
                                }
                            }
                            _ => {}
                        }
                    }
                    Event::End(e) => match e.local_name().as_ref() {
                        b"part" => parte = None,
                        b"object" => obj = None,
                        _ => {}
                    },
                    Event::Eof => break,
                    _ => {}
                }
                buf.clear();
            }
        }
        Some(b)
    }

    fn cor(&self, filamento: u32) -> Option<[u8; 3]> {
        self.filamentos.get((filamento as usize).checked_sub(1)?).copied()
    }
}

/// As cores `"#…"` da lista `chave` num JSON (sem montar o JSON todo: só esta chave importa).
fn lista_de_cores(json: &str, chave: &str) -> Vec<[u8; 3]> {
    let Some(i) = json.find(&format!("\"{chave}\"")) else { return Vec::new() };
    let resto = &json[i..];
    let (Some(a), Some(b)) = (resto.find('['), resto.find(']')) else { return Vec::new() };
    if b < a {
        return Vec::new();
    }
    resto[a + 1..b].split(',').filter_map(|s| ler_cor(s.trim().trim_matches('"').as_bytes())).collect()
}

struct Montagem<'a> {
    modelos: &'a HashMap<String, Modelo>,
    /// Paleta de cada arquivo já passada para a paleta da saída.
    mapas: HashMap<String, Vec<u16>>,
    bambu: Option<Bambu>,
    saida: Malha,
    cor_tri: Vec<u16>,
    faltou: bool,
}

impl Montagem<'_> {
    /// Põe o objeto `id` do arquivo `arq` na saída, com a transformação `t`. `cor` vem de cima (o filamento do
    /// objeto ou da peça); `raiz` é o objeto do `<build>` (o Bambu guarda o filamento das peças por ele).
    fn instanciar(&mut self, arq: &str, id: u32, t: &Transf, cor: u16, raiz: u32, prof: u32) {
        let Some(m) = self.modelos.get(arq) else {
            self.faltou = true;
            return;
        };
        let Some(o) = m.objetos.get(&id) else {
            self.faltou = true;
            return;
        };
        if prof > 32 {
            return;
        }
        if !o.triangulos.is_empty() && self.saida.triangulos.len() < MAX_TRIANGULOS {
            if !self.mapas.contains_key(arq) {
                let mapa = m.paleta.iter().map(|c| self.saida.indice_cor(*c)).collect();
                self.mapas.insert(arq.to_string(), mapa);
            }
            let filamentos: Vec<u16> = match &self.bambu {
                Some(b) => b.filamentos.clone().into_iter().map(|c| self.saida.indice_cor(c)).collect(),
                None => Vec::new(),
            };
            let mapa = &self.mapas[arq];
            let base = self.saida.vertices.len() as u32;
            self.saida.vertices.extend(o.vertices.iter().map(|v| aplicar(t, *v)));
            let cabe = (MAX_TRIANGULOS - self.saida.triangulos.len()).min(o.triangulos.len());
            self.saida.triangulos.extend(o.triangulos[..cabe].iter().map(|tr| [tr[0] + base, tr[1] + base, tr[2] + base]));
            for i in 0..cabe {
                let pint = o.pintura.get(i).copied().unwrap_or(0);
                let c = if pint > 0 && (pint as usize) <= filamentos.len() {
                    filamentos[pint as usize - 1]
                } else {
                    match o.cor_tri.get(i) {
                        Some(&c) if c != SEM_COR => mapa.get(c as usize).copied().unwrap_or(cor),
                        _ => cor,
                    }
                };
                self.cor_tri.push(c);
            }
        }
        for c in &o.componentes {
            let arq_c = c.caminho.clone().unwrap_or_else(|| arq.to_string());
            let cor_c = match self.bambu.as_ref().and_then(|b| b.parte.get(&(raiz, c.id)).and_then(|&f| b.cor(f))) {
                Some(rgb) => self.saida.indice_cor(rgb),
                None => cor,
            };
            self.instanciar(&arq_c, c.id, &compor(&c.t, t), cor_c, raiz, prof + 1);
        }
    }
}

pub fn ler(f: &Fonte, p: &Progresso) -> Result<Malha, String> {
    let es = {
        let mut r = f.abrir().map_err(|e| e.to_string())?;
        zip::entradas(&mut *r).map_err(|e| format!("o 3MF não é um zip válido: {e}"))?
    };
    p.somar_total(es.iter().filter(|e| e.nome.to_lowercase().ends_with(".model")).map(|e| e.comprimido).sum());
    let raiz_nome = caminho_raiz(f, &es);
    let contagem = AtomicUsize::new(0);
    let raiz = ler_parte(f, &es, &raiz_nome, p, &contagem)?;
    // os arquivos de objeto à parte: cada thread lê um (o deflate e o XML são o grosso do tempo)
    let mut outros: Vec<String> = raiz.objetos.values().flat_map(|o| o.componentes.iter()).chain(&raiz.itens).filter_map(|c| c.caminho.clone()).filter(|c| *c != raiz_nome).collect();
    outros.sort();
    outros.dedup();
    let mut modelos: HashMap<String, Modelo> = HashMap::new();
    let erros: Mutex<Vec<String>> = Mutex::new(Vec::new());
    if !outros.is_empty() {
        let fila = Mutex::new(outros.clone());
        let lidos = Mutex::new(Vec::new());
        let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(outros.len()).max(1);
        std::thread::scope(|s| {
            for _ in 0..n {
                s.spawn(|| loop {
                    let Some(nome) = fila.lock().unwrap().pop() else { break };
                    match ler_parte(f, &es, &nome, p, &contagem) {
                        Ok(m) => lidos.lock().unwrap().push((nome, m)),
                        Err(e) => erros.lock().unwrap().push(format!("{nome}: {e}")),
                    }
                });
            }
        });
        modelos.extend(lidos.into_inner().unwrap());
    }
    if p.cancelado() {
        return Err(crate::CANCELADO.into());
    }
    let escala = raiz.escala;
    let itens = raiz.itens.clone();
    let cortado = raiz.cortado || modelos.values().any(|m| m.cortado);
    modelos.insert(raiz_nome.clone(), raiz);
    let bambu = Bambu::ler(f, &es);
    let mut mt = Montagem { modelos: &modelos, mapas: HashMap::new(), bambu, saida: Malha::default(), cor_tri: Vec::new(), faltou: false };
    for it in &itens {
        let cor = match mt.bambu.as_ref() {
            // no Bambu, objeto sem filamento marcado usa o primeiro
            Some(b) => b.cor(b.objeto.get(&it.id).copied().unwrap_or(1)).map(|c| mt.saida.indice_cor(c)).unwrap_or(SEM_COR),
            None => SEM_COR,
        };
        let arq = it.caminho.clone().unwrap_or_else(|| raiz_nome.clone());
        mt.instanciar(&arq, it.id, &it.t, cor, it.id, 0);
    }
    let mut saida = mt.saida;
    if mt.cor_tri.iter().any(|&c| c != SEM_COR) {
        saida.cor_tri = mt.cor_tri;
    }
    if escala != 1. {
        for v in &mut saida.vertices {
            for x in v.iter_mut() {
                *x *= escala;
            }
        }
    }
    let erros = erros.into_inner().unwrap();
    if let Some(e) = erros.first()
        && saida.triangulos.is_empty()
    {
        return Err(e.clone());
    }
    if cortado || saida.triangulos.len() >= MAX_TRIANGULOS {
        saida.aviso = Some(format!("O modelo passa de {} milhões de triângulos: mostrando só uma parte.", MAX_TRIANGULOS / 1_000_000));
    } else if mt.faltou || !erros.is_empty() {
        saida.aviso = Some("Parte do modelo não pôde ser lida.".into());
    }
    Ok(saida)
}
