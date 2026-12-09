//! O avatar em pixel art da barra lateral (crate `arte`): o recorte de cabeça e ombros, ampliado por vizinho mais
//! próximo já na escala da tela (o GPUI não amplia a imagem e o pixel fica nítido). A moldura recorta como o app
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
