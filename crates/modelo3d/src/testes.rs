use super::*;
use crate::tresmf::{compor, estado_pintura, IDENTIDADE};

/// Os 12 triângulos de um cubo de lado `l` com o canto em `o`.
fn cubo(o: [f32; 3], l: f32) -> (Vec<[f32; 3]>, Vec<[u32; 3]>) {
    let mut v = Vec::new();
    for i in 0..8u32 {
        v.push([o[0] + l * (i & 1) as f32, o[1] + l * ((i >> 1) & 1) as f32, o[2] + l * ((i >> 2) & 1) as f32]);
    }
    let t = vec![[0, 2, 1], [1, 2, 3], [4, 5, 6], [5, 7, 6], [0, 1, 4], [1, 5, 4], [2, 6, 3], [3, 6, 7], [0, 4, 2], [2, 4, 6], [1, 3, 5], [3, 7, 5]];
    (v, t)
}

fn stl_ascii(v: &[[f32; 3]], t: &[[u32; 3]]) -> String {
    let mut s = String::from("solid cubo\n");
    for tr in t {
        s.push_str("  facet normal 0 0 0\n    outer loop\n");
        for &i in tr {
            let p = v[i as usize];
            s.push_str(&format!("      vertex {} {} {}\n", p[0], p[1], p[2]));
        }
        s.push_str("    endloop\n  endfacet\n");
    }
    s.push_str("endsolid cubo\n");
    s
}

fn stl_binario(v: &[[f32; 3]], t: &[[u32; 3]]) -> Vec<u8> {
    // cabeçalho começando com "solid", como muitos exportadores fazem: tem que ser lido como binário
    let mut b = b"solid mas binario".to_vec();
    b.resize(80, b' ');
    b.extend((t.len() as u32).to_le_bytes());
    for tr in t {
        b.extend([0u8; 12]);
        for &i in tr {
            for x in v[i as usize] {
                b.extend(x.to_le_bytes());
            }
        }
        b.extend([0u8; 2]);
    }
    b
}

#[test]
fn stl_ascii_e_binario() {
    let (v, t) = cubo([1., 2., 3.], 10.);
    for (nome, dados) in [("a.stl", stl_ascii(&v, &t).into_bytes()), ("b.STL", stl_binario(&v, &t))] {
        let m = carregar_bytes(nome, dados).unwrap();
        assert_eq!(m.triangulos.len(), 12, "{nome}");
        let c = m.caixa().unwrap();
        assert_eq!(c.min, [1., 2., 3.], "{nome}");
        assert_eq!(c.max, [11., 12., 13.], "{nome}");
        assert_eq!(c.tamanho(), [10., 10., 10.]);
    }
}

#[test]
fn stl_binario_com_contagem_errada_usa_o_tamanho() {
    let (v, t) = cubo([0.; 3], 1.);
    let mut b = stl_binario(&v, &t);
    b[80..84].copy_from_slice(&0u32.to_le_bytes());
    // "solid" no começo e o número zerado: sem o tamanho batendo, não é ASCII válido nem binário certo; tenta o ASCII
    // e não acha vértice. Sem o "solid", vale o que cabe no arquivo.
    b[..5].copy_from_slice(b"xxxxx");
    let m = carregar_bytes("c.stl", b).unwrap();
    assert_eq!(m.triangulos.len(), 12);
}

#[test]
fn obj_com_quadrado_e_indice_negativo() {
    let obj = "# teste\nv 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvn 0 0 1\nf 1/1/1 2/2/1 3/3/1 4/4/1\nf -4 -2 -1\n";
    let m = carregar_bytes("q.obj", obj.as_bytes().to_vec()).unwrap();
    assert_eq!(m.triangulos, vec![[0, 1, 2], [0, 2, 3], [0, 2, 3]]);
}

fn malha_xml(v: &[[f32; 3]], t: &[[u32; 3]], extra_tri: &str) -> String {
    let mut s = String::from("<mesh><vertices>");
    for p in v {
        s.push_str(&format!("<vertex x=\"{}\" y=\"{}\" z=\"{}\"/>", p[0], p[1], p[2]));
    }
    s.push_str("</vertices><triangles>");
    for (k, tr) in t.iter().enumerate() {
        let e = if k == 0 { extra_tri } else { "" };
        s.push_str(&format!("<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\" {e}/>", tr[0], tr[1], tr[2]));
    }
    s.push_str("</triangles></mesh>");
    s
}

#[test]
fn tresmf_com_transformacoes_componentes_e_cores() {
    let (v, t) = cubo([0.; 3], 10.);
    let raiz = format!(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02"
       xmlns:m="http://schemas.microsoft.com/3dmanufacturing/material/2015/02"
       xmlns:p="http://schemas.microsoft.com/3dmanufacturing/production/2015/06">
 <resources>
  <basematerials id="5"><base name="vermelho" displaycolor="#FF0000"/><base name="azul" displaycolor="#0000FFFF"/></basematerials>
  <m:colorgroup id="6"><m:color color="#00FF00"/></m:colorgroup>
  <object id="1" type="model" pid="5" pindex="1">{}</object>
  <object id="2" type="model">
   <components>
    <component objectid="1" transform="1 0 0 0 1 0 0 0 1 0 0 100"/>
    <component p:path="/3D/Objects/outro.model" objectid="7"/>
   </components>
  </object>
 </resources>
 <build>
  <item objectid="1" transform="2 0 0 0 2 0 0 0 2 5 0 0"/>
  <item objectid="2" transform="1 0 0 0 1 0 0 0 1 -50 0 0"/>
 </build>
</model>"##,
        malha_xml(&v, &t, r#"pid="6" p1="0""#)
    );
    let outro = format!(r#"<model unit="millimeter"><resources><object id="7">{}</object></resources><build/></model>"#, malha_xml(&v, &t, ""));
    let rels = r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>"#;
    let zip = crate::zip::montar(&[("_rels/.rels", rels.as_bytes(), false), ("3D/3dmodel.model", raiz.as_bytes(), true), ("3D/Objects/outro.model", outro.as_bytes(), true)]);
    let m = carregar_bytes("x.3mf", zip).unwrap();
    // o cubo do item 1, o do componente 1 dentro do 2 e o do outro arquivo
    assert_eq!(m.triangulos.len(), 36);
    let c = m.caixa().unwrap();
    assert_eq!(c.min, [-50., 0., 0.]);
    assert_eq!(c.max, [25., 20., 110.]);
    // cores: o 1º triângulo do objeto 1 é verde (colorgroup), o resto azul (o pid/pindex do objeto); o do outro
    // arquivo não tem cor
    assert_eq!(m.cor_tri.len(), 36);
    let cor = |i: usize| m.cor_tri[i] != SEM_COR;
    assert_eq!(m.cores[m.cor_tri[0] as usize], [0, 255, 0]);
    assert_eq!(m.cores[m.cor_tri[1] as usize], [0, 0, 255]);
    assert!((24..36).all(|i| !cor(i)));
    assert!(m.aviso.is_none());
}

#[test]
fn tresmf_sem_rels_e_em_centimetros() {
    let (v, t) = cubo([0.; 3], 1.);
    let raiz = format!(r#"<model unit="centimeter"><resources><object id="3">{}</object></resources><build><item objectid="3"/></build></model>"#, malha_xml(&v, &t, ""));
    let zip = crate::zip::montar(&[("3D/3DModel.model", raiz.as_bytes(), false)]);
    let m = carregar_bytes("y.3mf", zip).unwrap();
    assert_eq!(m.caixa().unwrap().max, [10., 10., 10.]);
}

#[test]
fn transformacoes_se_compoem_na_ordem_do_3mf() {
    // escala 2 e depois translada 5 em x
    let a = [2., 0., 0., 0., 2., 0., 0., 0., 2., 0., 0., 0.];
    let b = [1., 0., 0., 0., 1., 0., 0., 0., 1., 5., 0., 0.];
    let p = tresmf::aplicar(&compor(&a, &b), [1., 1., 1.]);
    assert_eq!(p, [7., 2., 2.]);
    assert_eq!(compor(&IDENTIDADE, &b), b);
}

#[test]
fn pintura_do_bambu() {
    assert_eq!(estado_pintura(b"4"), 1);
    assert_eq!(estado_pintura(b"8"), 2);
    // estado 3 em diante usa o dígito seguinte (lido do fim): C = "3 + próximo"
    assert_eq!(estado_pintura(b"1C"), 4);
    assert_eq!(estado_pintura(b""), 0);
    // dividido em 2 (lados = 1): metade com 2, metade com 1
    assert!(matches!(estado_pintura(b"841"), 1 | 2));
}

#[test]
fn camera_enquadra_o_centro_no_meio_da_imagem() {
    let c = Caixa { min: [0.; 3], max: [10., 20., 30.] };
    for vista in [VistaPadrao::Frente, VistaPadrao::Topo, VistaPadrao::Lado, VistaPadrao::Iso] {
        let cam = Camera::enquadrar(&c, vista);
        let b = cam.base(200, 100);
        let (x, y, _) = b.projetar(c.centro()).unwrap();
        assert!((x - 100.).abs() < 1e-3 && (y - 50.).abs() < 1e-3, "{vista:?}");
        // os cantos da caixa cabem na imagem
        for i in 0..8 {
            let p = [if i & 1 == 0 { 0. } else { 10. }, if i & 2 == 0 { 0. } else { 20. }, if i & 4 == 0 { 0. } else { 30. }];
            let (x, y, _) = b.projetar(p).unwrap();
            assert!((0. ..=200.).contains(&x) && (0. ..=100.).contains(&y), "{vista:?} {p:?}");
        }
    }
    // na frente, +Z fica para cima na tela e +X para a direita
    let cam = Camera::enquadrar(&c, VistaPadrao::Frente);
    let b = cam.base(100, 100);
    let (x0, y0, _) = b.projetar([0., 10., 0.]).unwrap();
    let (x1, y1, _) = b.projetar([10., 10., 30.]).unwrap();
    assert!(x1 > x0 && y1 < y0);
}

#[test]
fn rasterizador_desenha_o_cubo() {
    let (v, t) = cubo([-5.; 3], 10.);
    let m = Malha { vertices: v, triangulos: t, ..Default::default() };
    let caixa = m.caixa().unwrap();
    let cam = Camera::enquadrar(&caixa, VistaPadrao::Iso);
    let op = Opcoes::default();
    let q = desenhar(&m, &cam, 120, 80, &op);
    assert_eq!((q.largura, q.altura, q.bgra.len()), (120, 80, 120 * 80 * 4));
    // o meio é do cubo (opaco), o canto é fundo (transparente)
    assert_eq!(q.pixel(60, 40)[3], 255);
    assert_eq!(q.pixel(0, 0), [0, 0, 0, 0]);
    // as três faces visíveis na isométrica têm sombras diferentes
    let topo = q.pixel(60, 22);
    let baixo = q.pixel(52, 55);
    assert_eq!(topo[3], 255);
    assert_ne!(topo, baixo);
    // com arestas, aparece mais linha escura
    let escuros = |q: &Quadro| (0..q.altura).flat_map(|y| (0..q.largura).map(move |x| (x, y))).filter(|&(x, y)| q.pixel(x, y)[3] == 255 && q.pixel(x, y)[0] < 100).count();
    let qa = desenhar(&m, &cam, 120, 80, &Opcoes { arestas: true, ..op });
    assert!(escuros(&qa) > escuros(&q));
}

#[test]
fn z_buffer_mostra_o_mais_perto_em_qualquer_ordem() {
    // dois quadrados de frente para a câmera (olhando de −Y): o vermelho em y=0 (mais perto), o azul em y=5
    let quad = |y: f32, l: f32| -> Vec<[f32; 3]> { vec![[-l, y, -l], [l, y, -l], [l, y, l], [-l, y, l]] };
    for vermelho_primeiro in [true, false] {
        let mut vs = Vec::new();
        let (mut perto, mut longe) = (quad(0., 2.), quad(5., 4.));
        if !vermelho_primeiro {
            std::mem::swap(&mut perto, &mut longe);
        }
        vs.extend(perto);
        vs.extend(longe);
        let tris = vec![[0, 1, 2], [0, 2, 3], [4, 5, 6], [4, 6, 7]];
        let (c0, c1) = if vermelho_primeiro { (0u16, 1u16) } else { (1, 0) };
        let m = Malha { vertices: vs, triangulos: tris, cor_tri: vec![c0, c0, c1, c1], cores: vec![[255, 0, 0], [0, 0, 255]], aviso: None, placas: Vec::new() };
        let cam = Camera { alvo: [0., 0., 0.], giro: 0., elevacao: 0., distancia: 30., fov: 30f32.to_radians(), raio: 5. };
        let q = desenhar(&m, &cam, 64, 64, &Opcoes { contorno: false, ..Opcoes::default() });
        let meio = q.pixel(32, 32);
        assert!(meio[0] > meio[2], "o vermelho (perto) cobre o azul: {meio:?}, vermelho primeiro: {vermelho_primeiro}");
        // fora do quadrado pequeno, só o azul
        let borda = q.pixel(32, 20);
        assert!(borda[2] > borda[0], "{borda:?}");
    }
}

#[test]
fn enquadrar_na_malha_aproveita_a_imagem() {
    // uma barra comprida: na isométrica, a caixa sobra; os vértices cabem e chegam perto da borda
    let (v, t) = cubo([0.; 3], 1.);
    let v: Vec<[f32; 3]> = v.iter().map(|p| [p[0] * 100., p[1] * 5., p[2] * 5.]).collect();
    let m = Malha { vertices: v.clone(), triangulos: t, ..Default::default() };
    let caixa = m.caixa().unwrap();
    let cam = Camera::enquadrar_malha(&m, &caixa, VistaPadrao::Iso);
    assert!(cam.distancia <= Camera::enquadrar(&caixa, VistaPadrao::Iso).distancia);
    let b = cam.base(100, 100);
    let mut maior = 0f32;
    for p in &v {
        let (x, y, _) = b.projetar(*p).unwrap();
        assert!((0. ..=100.).contains(&x) && (0. ..=100.).contains(&y), "{x} {y}");
        maior = maior.max((x - 50.).abs()).max((y - 50.).abs());
    }
    assert!(maior > 40., "{maior}");
}

#[test]
fn zoom_no_mouse_deixa_o_ponto_parado() {
    let c = Caixa { min: [0.; 3], max: [10.; 3] };
    let mut cam = Camera::enquadrar(&c, VistaPadrao::Frente);
    let b = cam.base(200, 200);
    // o ponto no plano do alvo que aparece em (150, 60)
    let por_px = cam.distancia / b.focal;
    let p = camera::soma(cam.alvo, camera::soma(camera::esc(b.direita, 50. * por_px), camera::esc(b.cima, 40. * por_px)));
    cam.zoom_em(3., 50., -40., 200.);
    let (x, y, _) = cam.base(200, 200).projetar(p).unwrap();
    assert!((x - 150.).abs() < 0.01 && (y - 60.).abs() < 0.01, "{x} {y}");
}

/// O STL binário com um atributo por triângulo e o cabeçalho dado.
fn stl_com_atributos(cab: &[u8], v: &[[f32; 3]], t: &[[u32; 3]], attr: impl Fn(usize) -> u16) -> Vec<u8> {
    let mut b = stl_binario(v, t);
    b[..80].fill(b' ');
    b[..cab.len()].copy_from_slice(cab);
    for i in 0..t.len() {
        let o = 84 + i * 50 + 48;
        b[o..o + 2].copy_from_slice(&attr(i).to_le_bytes());
    }
    b
}

#[test]
fn stl_com_cor_do_viscam() {
    let (v, t) = cubo([0.; 3], 1.);
    // bit 15 = cor válida; vermelho puro nos bits 10–14; o triângulo 1 sem cor (bit 15 desligado)
    let b = stl_com_atributos(b"exportado", &v, &t, |i| match i {
        0 => 0x8000 | (31 << 10),
        1 => 31,
        _ => 0x8000 | (31 << 5) | 31,
    });
    let m = carregar_bytes("v.stl", b).unwrap();
    assert_eq!(m.cor_tri.len(), 12);
    assert_eq!(m.cores[m.cor_tri[0] as usize], [255, 0, 0]);
    assert_eq!(m.cor_tri[1], SEM_COR);
    assert_eq!(m.cores[m.cor_tri[2] as usize], [0, 255, 255]);
    // sem bit 15 em nenhum: sem cor
    let b = stl_com_atributos(b"x", &v, &t, |_| 1234);
    assert!(carregar_bytes("v.stl", b).unwrap().cor_tri.is_empty());
}

#[test]
fn stl_com_cor_do_magics() {
    let (v, t) = cubo([0.; 3], 1.);
    // a cor do objeto no cabeçalho (RGBA); no atributo, vermelho nos bits baixos e bit 15 = usar a do objeto
    let mut cab = b"COLOR=".to_vec();
    cab.extend([10, 20, 30, 255]);
    cab.extend(b",MATERIAL=");
    cab.extend([1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255]);
    let b = stl_com_atributos(&cab, &v, &t, |i| match i {
        0 => 31,
        1 => 31 << 10,
        _ => 0x8000,
    });
    let m = carregar_bytes("m.stl", b).unwrap();
    assert_eq!(m.cores[m.cor_tri[0] as usize], [255, 0, 0]);
    assert_eq!(m.cores[m.cor_tri[1] as usize], [0, 0, 255]);
    assert_eq!(m.cores[m.cor_tri[5] as usize], [10, 20, 30]);
    // atributos todos zerados: a cor do objeto em tudo (não preto)
    let b = stl_com_atributos(&cab, &v, &t, |_| 0);
    let m = carregar_bytes("m.stl", b).unwrap();
    assert!(m.cor_tri.iter().all(|&c| m.cores[c as usize] == [10, 20, 30]));
}

#[test]
fn obj_com_materiais_do_mtl() {
    let obj = "mtllib cores.mtl\nv 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nusemtl Vermelho\nf 1 2 3\nusemtl nao_existe\nf 1 3 4\nusemtl Azul claro\nf 1 2 4\n";
    let mtl = "# do Blender\nnewmtl Vermelho\nKa 0 0 0\nKd 1.0 0.0 0.0\nnewmtl Azul claro\nKd 0.2 0.4 1\nmap_Kd textura.png\n";
    let abrir = |nome: &str| (nome == "cores.mtl").then(|| mtl.as_bytes().to_vec());
    let m = obj::ler(std::io::Cursor::new(obj.as_bytes()), &abrir).unwrap();
    assert_eq!(m.triangulos.len(), 3);
    assert_eq!(m.cores[m.cor_tri[0] as usize], [255, 0, 0]);
    assert_eq!(m.cor_tri[1], SEM_COR);
    assert_eq!(m.cores[m.cor_tri[2] as usize], [51, 102, 255]);
    // sem o .mtl: sem cor
    let m = obj::ler(std::io::Cursor::new(obj.as_bytes()), &|_| None).unwrap();
    assert!(m.cor_tri.is_empty());
}

#[test]
fn obj_com_mtl_no_disco_e_cor_por_vertice() {
    let pasta = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/teste/modelo3d-obj-{}", std::process::id()));
    std::fs::create_dir_all(pasta.join("mat")).unwrap();
    std::fs::write(pasta.join("mat/a.mtl"), "newmtl verde\nKd 0 1 0\n").unwrap();
    std::fs::write(pasta.join("p.obj"), "mtllib mat/a.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nusemtl verde\nf 1 2 3\n").unwrap();
    let m = carregar(&pasta.join("p.obj"), &Progresso::default()).unwrap();
    assert_eq!(m.cores[m.cor_tri[0] as usize], [0, 255, 0]);
    // cor por vértice (MeshLab): a média dos três, por cima do material
    std::fs::write(pasta.join("q.obj"), "mtllib mat/a.mtl\nusemtl verde\nv 0 0 0 1 0 0\nv 1 0 0 1 0 0\nv 0 1 0 1 0 0\nf 1 2 3\n").unwrap();
    let m = carregar(&pasta.join("q.obj"), &Progresso::default()).unwrap();
    assert_eq!(m.cores[m.cor_tri[0] as usize], [255, 0, 0]);
    let _ = std::fs::remove_dir_all(&pasta);
}

/// Um 3MF do Bambu com 3 placas na grade (2 colunas, cama de 200×200: passo de 240 mm): o objeto 1 na placa 1, o 2
/// (duas instâncias) na 2, o 3 sem placa na lista mas na posição da 3 e o 4 longe de todas.
fn tresmf_com_placas(com_lista: bool) -> Vec<u8> {
    let (v, t) = cubo([-5.; 3], 10.);
    let objs: String = (1..=4).map(|i| format!(r#"<object id="{i}" type="model">{}</object>"#, malha_xml(&v, &t, ""))).collect();
    let raiz = format!(
        r#"<model unit="millimeter"><resources>{objs}</resources><build>
  <item objectid="2" transform="1 0 0 0 1 0 0 0 1 320 100 5"/>
  <item objectid="1" transform="1 0 0 0 1 0 0 0 1 100 100 5"/>
  <item objectid="3" transform="1 0 0 0 1 0 0 0 1 90 -150 5"/>
  <item objectid="2" transform="1 0 0 0 1 0 0 0 1 360 130 5"/>
  <item objectid="4" transform="1 0 0 0 1 0 0 0 1 5000 5000 5"/>
</build></model>"#
    );
    let placa = |n: u32, nome: &str, insts: &[(u32, u32)]| {
        let mi: String = insts.iter().map(|(o, i)| format!(r#"<model_instance><metadata key="object_id" value="{o}"/><metadata key="instance_id" value="{i}"/></model_instance>"#)).collect();
        format!(r#"<plate><metadata key="plater_id" value="{n}"/><metadata key="plater_name" value="{nome}"/>{mi}</plate>"#)
    };
    let cfg = format!(
        r#"<config><object id="1"><metadata key="extruder" value="1"/></object>{}{}{}</config>"#,
        placa(1, "", &[(1, 0)]),
        placa(2, "Peças", &[(2, 0), (2, 1)]),
        placa(3, "", &[])
    );
    let proj = r##"{ "filament_colour": ["#FF0000"], "printable_area": ["0x0", "200x0", "200x200", "0x200"] }"##;
    let mut arqs: Vec<(&str, &[u8], bool)> = vec![("3D/3dmodel.model", raiz.as_bytes(), true), ("Metadata/project_settings.config", proj.as_bytes(), false)];
    if com_lista {
        arqs.push(("Metadata/model_settings.config", cfg.as_bytes(), true));
    } else {
        for n in ["Metadata/plate_1.json", "Metadata/plate_2.json", "Metadata/plate_3.json"] {
            arqs.push((n, b"{}", false));
        }
    }
    crate::zip::montar(&arqs)
}

#[test]
fn tresmf_do_bambu_com_placas_separadas() {
    let m = carregar_bytes("placas.3mf", tresmf_com_placas(true)).unwrap();
    assert_eq!(m.triangulos.len(), 60);
    assert_eq!(m.placas.len(), 3);
    assert_eq!(m.placas.iter().map(|p| p.numero).collect::<Vec<_>>(), [1, 2, 3]);
    assert_eq!(m.placas[1].nome, "Peças");
    assert_eq!(m.placas.iter().map(|p| p.triangulos.len()).collect::<Vec<_>>(), [12, 24, 12]);
    assert_eq!(m.placas[1].origem, [240., 0.]);
    assert_eq!(m.placas[2].origem, [0., -240.]);
    // a placa 2 sozinha: as duas instâncias, de volta à cama (320 − 240 = 80 e 360 − 240 = 120)
    let p2 = m.so_placa(1).unwrap();
    assert_eq!(p2.triangulos.len(), 24);
    let c = p2.caixa().unwrap();
    assert_eq!(c.min, [75., 95., 0.]);
    assert_eq!(c.max, [125., 135., 10.]);
    assert!(p2.triangulos.iter().flatten().all(|&i| (i as usize) < p2.vertices.len()));
    // a 3, pela posição: o objeto 3 em (90, −150) → (90, 90)
    let c = m.so_placa(2).unwrap().caixa().unwrap();
    assert_eq!(c.min, [85., 85., 0.]);
    // a cor (o filamento 1) acompanha
    assert!(p2.cor_tri.iter().all(|&c| p2.cores[c as usize] == [255, 0, 0]));
    assert!(m.so_placa(3).is_none());
    // sem a lista no model_settings: tudo pela posição (as plate_N.json dizem quantas são)
    let m = carregar_bytes("placas.3mf", tresmf_com_placas(false)).unwrap();
    assert_eq!(m.placas.iter().map(|p| p.triangulos.len()).collect::<Vec<_>>(), [12, 24, 12]);
}

#[test]
fn tresmf_de_uma_placa_nao_separa() {
    let (v, t) = cubo([0.; 3], 1.);
    let raiz = format!(r#"<model><resources><object id="1">{}</object></resources><build><item objectid="1"/></build></model>"#, malha_xml(&v, &t, ""));
    let cfg = r#"<config><plate><metadata key="plater_id" value="1"/><model_instance><metadata key="object_id" value="1"/><metadata key="instance_id" value="0"/></model_instance></plate></config>"#;
    let zip = crate::zip::montar(&[("3D/3dmodel.model", raiz.as_bytes(), false), ("Metadata/model_settings.config", cfg.as_bytes(), false)]);
    assert!(carregar_bytes("u.3mf", zip).unwrap().placas.is_empty());
}
