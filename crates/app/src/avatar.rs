//! O avatar em pixel art da barra lateral (crate `arte`, idêntico ao app original): o recorte de cabeça e ombros,
//! ampliado por vizinho mais próximo já na escala da tela (o GPUI não amplia a imagem e o pixel fica nítido).
//! A moldura recorta como o app original: imagem centrada na horizontal e encostada embaixo.

use gpui::RenderImage;
use nucleo::tipos::{AgentInfo, AgentKind};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default)]
pub struct Avatares {
    cache: RefCell<HashMap<String, Arc<RenderImage>>>,
}

impl Avatares {
    /// A imagem do agente com `escala` px por pixel do boneco (2 na barra lateral, vezes a escala da tela).
    pub fn de(&self, a: &AgentInfo, escala: u32) -> Arc<RenderImage> {
        let parts = a.parts.as_ref().and_then(arte::AppearanceParts::do_json);
        let sub = a.kind == AgentKind::Sub;
        let chave = format!("{}:{}:{}:{}:{}", a.seed, a.look, sub, arte::parts_key(parts.as_ref()), escala);
        if let Some(img) = self.cache.borrow().get(&chave) {
            return img.clone();
        }
        let (l, h, mut rgba) = arte::avatar_rgba(a.seed, a.look, sub, parts.as_ref(), escala.max(1));
        // o GPUI guarda as imagens em BGRA
        for px in rgba.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
        let buf = image::RgbaImage::from_raw(l, h, rgba).expect("tamanho do avatar");
        let img = Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(buf)]));
        let mut cache = self.cache.borrow_mut();
        if cache.len() > 400 {
            cache.clear();
        }
        cache.insert(chave, img.clone());
        img
    }
}
