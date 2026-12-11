//! Os avatares em pixel art (crate `arte`): na barra lateral, o boneco de corpo inteiro na ação do estado
//! ([`Avatares::pose`]); nos outros lugares, o recorte de cabeça e ombros. Ampliados por vizinho mais próximo já na
//! escala da tela (o GPUI não amplia a imagem e o pixel fica nítido). A moldura recorta como o app
//! original: imagem centrada na horizontal e encostada embaixo.
//!
//! Dois estilos (Configurações > Aparência > Estilo dos agentes): jogadores de beisebol (o boné na cor do estado e,
//! no corpo inteiro, a jogada do estado) ou as pessoas do escritório.

use gpui::RenderImage;
use nucleo::tipos::{AgentInfo, AgentKind, AgentStatus};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

/// A jogada de cada estado: trabalhando rebate, esperando o shell corre, precisando de você pede tempo e o resto fica
/// no banco.
pub fn jogada(status: AgentStatus) -> arte::Jogada {
    match status {
        AgentStatus::Working => arte::Jogada::Rebatendo,
        AgentStatus::Shell => arte::Jogada::Correndo,
        AgentStatus::Waiting => arte::Jogada::PedindoTempo,
        AgentStatus::Idle | AgentStatus::Done | AgentStatus::Offline => arte::Jogada::NoBanco,
    }
}

/// A pose da pessoa do escritório em cada estado (e se sentada): trabalhando digita, esperando o shell espera, precisando
/// de você levanta a mão e o resto fica sentado.
pub fn pose_da_pessoa(status: AgentStatus) -> (arte::Pose, Option<bool>) {
    match status {
        AgentStatus::Working => (arte::Pose::Type, Some(true)),
        AgentStatus::Shell => (arte::Pose::Wait, None),
        AgentStatus::Waiting => (arte::Pose::RaiseHand, Some(true)),
        AgentStatus::Idle | AgentStatus::Done | AgentStatus::Offline => (arte::Pose::Sit, Some(true)),
    }
}

/// Quantos pixels da tela por pixel do boneco cabem numa moldura de `altura` px (a maior escala inteira em que os 34
/// pixels de altura cabem; no mínimo 1) e o tamanho da imagem em px da interface, para o pixel ficar nítido em qualquer
/// escala da tela.
pub fn escala_do_corpo(altura: f32, escala_tela: f32) -> (u32, f32, f32) {
    let e = ((altura * escala_tela) / 34.0).floor().max(1.0) as u32;
    (e, 24.0 * e as f32 / escala_tela, 34.0 * e as f32 / escala_tela)
}

/// Milissegundos de um relógio que só anda para a frente (o quadro das animações: todas andam juntas).
pub fn relogio_ms() -> u64 {
    static INICIO: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    INICIO.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

/// Imagem RGBA (a do `arte`) para o GPUI, que guarda em BGRA.
pub fn render_image(im: arte::Imagem) -> Arc<RenderImage> {
    let mut rgba = im.rgba;
    for px in rgba.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let buf = image::RgbaImage::from_raw(im.largura, im.altura, rgba).expect("tamanho da imagem");
    Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(buf)]))
}

pub struct Avatares {
    cache: RefCell<HashMap<String, Arc<RenderImage>>>,
    /// Os agentes como jogadores (e não pessoas): quem desenha atualiza com as preferências a cada render.
    jogadores: Cell<bool>,
}

impl Default for Avatares {
    fn default() -> Self {
        Avatares { cache: Default::default(), jogadores: Cell::new(true) }
    }
}

impl Avatares {
    /// O estilo dos agentes (`Preferencias::jogadores`).
    pub fn definir_estilo(&self, jogadores: bool) {
        self.jogadores.set(jogadores);
    }

    pub fn jogadores(&self) -> bool {
        self.jogadores.get()
    }

    fn guardar(&self, chave: String, gerar: impl FnOnce() -> arte::Imagem) -> Arc<RenderImage> {
        if let Some(img) = self.cache.borrow().get(&chave) {
            return img.clone();
        }
        let img = render_image(gerar());
        let mut cache = self.cache.borrow_mut();
        if cache.len() > 400 {
            cache.clear();
        }
        cache.insert(chave, img.clone());
        img
    }

    /// A imagem do agente com `escala` px por pixel do boneco (2 na barra lateral, vezes a escala da tela), no estado
    /// que o agente diz (`a.status`).
    pub fn de(&self, a: &AgentInfo, escala: u32) -> Arc<RenderImage> {
        self.no_estado(a, a.status, escala)
    }

    /// Como [`Avatares::de`], com o estado que a tela mostra (esperando o shell conta mesmo com o agente "trabalhando"):
    /// o boné do jogador fica na cor dele.
    pub fn no_estado(&self, a: &AgentInfo, status: AgentStatus, escala: u32) -> Arc<RenderImage> {
        let parts = a.parts.as_ref().and_then(arte::AppearanceParts::do_json);
        let sub = a.kind == AgentKind::Sub;
        let escala = escala.max(1);
        let base = format!("{}:{}:{}:{}:{}", a.seed, a.look, sub, arte::parts_key(parts.as_ref()), escala);
        if !self.jogadores() {
            return self.guardar(format!("pessoa:{base}"), || arte::avatar(a.seed, arte::Look::do_char(a.look), sub, parts.as_ref(), escala));
        }
        let j = jogada(status);
        self.guardar(format!("jogador:{j:?}:{base}"), || arte::avatar_jogador(a.seed, arte::Look::do_char(a.look), sub, parts.as_ref(), Some(j), escala))
    }

    /// O boneco de corpo inteiro (24x34 pixels, ampliado por `escala`) parado na ação do `status` (o primeiro quadro, sem
    /// animar): a barra lateral. Jogador: a jogada ([`jogada`]). Pessoa: digitando sentada quando trabalha, esperando
    /// quando roda o shell, de mão levantada quando precisa de você e sentada no resto.
    pub fn pose(&self, a: &AgentInfo, status: AgentStatus, escala: u32) -> Arc<RenderImage> {
        let parts = a.parts.as_ref().and_then(arte::AppearanceParts::do_json);
        let sub = a.kind == AgentKind::Sub;
        let escala = escala.max(1);
        let base = format!("{}:{}:{}:{}:{}", a.seed, a.look, sub, arte::parts_key(parts.as_ref()), escala);
        let ap = || arte::aparencia_da_semente(a.seed, arte::Look::do_char(a.look), sub, parts.as_ref());
        if self.jogadores() {
            let j = jogada(status);
            return self.guardar(format!("pose-jogador:{j:?}:{base}"), || arte::ampliar(&arte::jogador_quadro(&ap(), arte::numero_da_semente(a.seed), Some(j), 0), escala));
        }
        let (pose, sentado) = pose_da_pessoa(status);
        self.guardar(format!("pose-pessoa:{pose:?}:{base}"), || {
            let ap = ap();
            let s = arte::desenhar_personagem(&arte::PedidoQuadro { pose, seated: sentado, ..arte::PedidoQuadro::parado(&ap) });
            arte::ampliar(&arte::Imagem { largura: s.buf.w as u32, altura: s.buf.h as u32, rgba: s.buf.data }, escala)
        })
    }

    /// O jogador de corpo inteiro (24x34 pixels do boneco, ampliado por `escala`) na jogada do `status`, no quadro de
    /// `relogio` (ms): a gaveta do agente.
    pub fn corpo(&self, a: &AgentInfo, status: AgentStatus, escala: u32, relogio: u64) -> Arc<RenderImage> {
        let parts = a.parts.as_ref().and_then(arte::AppearanceParts::do_json);
        let sub = a.kind == AgentKind::Sub;
        let escala = escala.max(1);
        let j = jogada(status);
        let quadro = j.quadro_em(relogio);
        let chave = format!("corpo:{j:?}:{quadro}:{}:{}:{}:{}:{}", a.seed, a.look, sub, arte::parts_key(parts.as_ref()), escala);
        self.guardar(chave, || {
            let ap = arte::aparencia_da_semente(a.seed, arte::Look::do_char(a.look), sub, parts.as_ref());
            arte::ampliar(&arte::jogador_quadro(&ap, arte::numero_da_semente(a.seed), Some(j), quadro), escala)
        })
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn agente(status: AgentStatus) -> AgentInfo {
        serde_json::from_value(serde_json::json!({
            "id": "conta:1", "kind": "main", "provider": null, "parentId": null, "personagem": null, "title": null,
            "status": status, "waitingFor": null, "activity": null, "model": null, "gitBranch": null, "permissionMode": null,
            "seed": 4242, "look": "m"
        }))
        .unwrap()
    }

    #[test]
    fn a_pose_de_corpo_inteiro_cabe_na_moldura_nitida() {
        assert_eq!(escala_do_corpo(36., 1.0), (1, 24., 34.));
        assert_eq!(escala_do_corpo(36., 2.0), (2, 24., 34.));
        let (e, w, h) = escala_do_corpo(36., 1.5);
        assert_eq!(e, 1);
        assert!(h <= 36. && (w - 16.).abs() < 0.01);
        let av = Avatares::default();
        for jogadores in [true, false] {
            av.definir_estilo(jogadores);
            let trabalhando = av.pose(&agente(AgentStatus::Working), AgentStatus::Working, 1);
            let parado = av.pose(&agente(AgentStatus::Idle), AgentStatus::Idle, 1);
            let (w, h) = (trabalhando.size(0).width.0, trabalhando.size(0).height.0);
            assert_eq!((w, h), (24, 34));
            assert!(!Arc::ptr_eq(&trabalhando, &parado), "a ação muda com o estado");
        }
    }

    #[test]
    fn cada_estado_tem_a_sua_jogada() {
        assert_eq!(jogada(AgentStatus::Working), arte::Jogada::Rebatendo);
        assert_eq!(jogada(AgentStatus::Shell), arte::Jogada::Correndo);
        assert_eq!(jogada(AgentStatus::Waiting), arte::Jogada::PedindoTempo);
        for s in [AgentStatus::Idle, AgentStatus::Done, AgentStatus::Offline] {
            assert_eq!(jogada(s), arte::Jogada::NoBanco);
        }
    }

    #[test]
    fn o_bone_muda_com_o_estado_e_o_estilo_volta_as_pessoas() {
        let av = Avatares::default();
        assert!(av.jogadores(), "jogadores é o padrão");
        let a = agente(AgentStatus::Working);
        let trabalhando = av.no_estado(&a, AgentStatus::Working, 2);
        // a mesma chave devolve a mesma imagem (do cache); outro estado, outra imagem
        assert!(Arc::ptr_eq(&trabalhando, &av.no_estado(&a, AgentStatus::Working, 2)));
        assert!(Arc::ptr_eq(&trabalhando, &av.de(&a, 2)));
        let shell = av.no_estado(&a, AgentStatus::Shell, 2);
        assert!(!Arc::ptr_eq(&trabalhando, &shell));
        assert_ne!(trabalhando.as_bytes(0), shell.as_bytes(0));
        // as pessoas não mudam com o estado
        av.definir_estilo(false);
        let p1 = av.no_estado(&a, AgentStatus::Working, 2);
        let p2 = av.no_estado(&a, AgentStatus::Shell, 2);
        assert_eq!(p1.as_bytes(0), p2.as_bytes(0));
        assert_ne!(p1.as_bytes(0), trabalhando.as_bytes(0));
        // o corpo inteiro anda com o relógio
        let d = arte::Jogada::Rebatendo.duracao_ms() as u64;
        let q0 = av.corpo(&a, AgentStatus::Working, 3, 0);
        let q1 = av.corpo(&a, AgentStatus::Working, 3, d);
        assert_ne!(q0.as_bytes(0), q1.as_bytes(0));
        assert_eq!(q0.size(0).width.0, 24 * 3);
        assert_eq!(q0.size(0).height.0, 34 * 3);
    }

    /// O pixel (BGRA, como o GPUI guarda) da cor `#rrggbb` aparece na imagem?
    fn tem_cor(img: &RenderImage, hex: &str) -> bool {
        let c = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap();
        let (r, g, b) = ((c >> 16) as u8, (c >> 8) as u8, c as u8);
        img.as_bytes(0).unwrap().chunks(4).any(|p| p[0] == b && p[1] == g && p[2] == r && p[3] == 255)
    }

    #[test]
    fn o_agente_de_outra_ia_veste_a_camisa_da_cor_dela() {
        // as peças que o escritório dá ao agente de cada IA (`nucleo::modelo::office::pecas_da_ia`)
        for ia in ponte_ias::Ia::TODAS {
            let oi = crate::outras_ias::outra_ia(ia);
            let mut a = agente(AgentStatus::Idle);
            a.parts = Some(nucleo::modelo::office::pecas_da_ia(&oi));
            a.outra_ia = Some(oi.clone());
            let comum = agente(AgentStatus::Idle);
            for jogadores in [true, false] {
                let av = Avatares::default();
                av.definir_estilo(jogadores);
                let img = av.de(&a, 2);
                assert!(tem_cor(&img, &oi.cor), "{ia:?} (jogadores: {jogadores}) sem a cor {}", oi.cor);
                assert!(!tem_cor(&av.de(&comum, 2), &oi.cor), "o agente do Claude não usa a cor de {ia:?}");
            }
        }
    }
}
