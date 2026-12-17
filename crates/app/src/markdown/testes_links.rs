//! Os links da resposta do agente na janela de teste da GPUI, pelo mesmo caminho do mouse de verdade: passar o mouse
//! por todo o texto (o sublinhado acompanha) e clicar em cada ponto. O caso do app que fechava ao clicar no endereço
//! com `?token=***` logo antes de um caminho do Windows. O navegador nunca abre: os endereços ficam numa lista.

use super::*;
use crate::ide::testes_arrasto::{caixa, preparar, redesenhar};
use gpui::{AppContext, Context, InteractiveElement, Modifiers, MouseButton, Point, Render, TestAppContext, VisualTestContext, Window};

const RESPOSTA: &str = "- Fiz a primeira versão da **bandeja modular para baixo do tampo**. Usei **text-to-cad** porque são peças que encaixam e dava para checar...\n\n  **Para ver em 3D:** http://127.0.0.1:3245/86b42d2a-4b7b-5354-b6e7-0cdbb685650c?token=*** (a montagem com 2 módulos, a ...)\n\n  **As peças** (fonte em modelos\\bandeja-cabos\\bandeja_cabos.py):\n";

fn cores() -> CoresMd {
    let c = gpui::hsla(0., 0., 0.8, 1.);
    CoresMd { codigo_fundo: c, forte: c, codigo: c, link: gpui::hsla(0.6, 0.8, 0.6, 1.), linha: c, linha_forte: c, apagado: c, marca: c, bloco_texto: c, titulo2: c }
}

struct Resposta {
    texto: String,
    ctx: CtxLinks,
}

impl Render for Resposta {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // como na conversa: o texto selecionável, com os caminhos relativos à pasta da sessão
        let md = crate::selecao::com(0, || render_com(&self.texto, &cores(), &self.ctx));
        div().size_full().child(div().debug_selector(|| "resposta".into()).w(px(520.)).child(md))
    }
}

fn janela<'a>(cx: &'a mut TestAppContext, texto: String, pasta: &std::path::Path) -> &'a mut VisualTestContext {
    preparar(cx);
    let ctx: CtxLinks = Some(std::rc::Rc::new(pasta.to_path_buf()));
    let (_, vcx) = cx.add_window_view(move |window, cx| {
        let r = cx.new(|_| Resposta { texto: texto.clone(), ctx: ctx.clone() });
        gpui_kit::base::Root::new(r, window, cx)
    });
    vcx.simulate_resize(gpui::size(px(700.), px(500.)));
    redesenhar(vcx);
    vcx
}

/// Passa o mouse por todo o texto, clica em cada ponto e devolve os endereços "abertos".
fn varrer(vcx: &mut VisualTestContext) -> Vec<String> {
    crate::links_ui::ABERTOS_NO_TESTE.with(|a| a.borrow_mut().clear());
    let b = caixa(vcx, "resposta".into());
    let nada = Modifiers::none();
    let mut y = b.origin.y + px(2.);
    while y < b.origin.y + b.size.height {
        let mut x = b.origin.x + px(2.);
        while x < b.origin.x + b.size.width {
            let p = Point { x, y };
            vcx.simulate_mouse_move(p, None, nada);
            vcx.run_until_parked();
            vcx.simulate_mouse_down(p, MouseButton::Left, nada);
            vcx.run_until_parked();
            vcx.simulate_mouse_up(p, MouseButton::Left, nada);
            vcx.run_until_parked();
            x += px(6.);
        }
        y += px(5.);
    }
    crate::links_ui::ABERTOS_NO_TESTE.with(|a| a.borrow().clone())
}

fn pasta_com_o_fonte() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join("modelos").join("bandeja-cabos")).unwrap();
    std::fs::write(d.path().join("modelos").join("bandeja-cabos").join("bandeja_cabos.py"), "x = 1\n").unwrap();
    d
}

#[gpui::test]
fn clicar_no_endereco_com_token_de_asteriscos(cx: &mut TestAppContext) {
    let d = pasta_com_o_fonte();
    let vcx = janela(cx, RESPOSTA.to_string(), d.path());
    let abertos = varrer(vcx);
    assert!(!abertos.is_empty(), "nenhum clique abriu o endereço");
    assert!(abertos.iter().all(|u| u == "http://127.0.0.1:3245/86b42d2a-4b7b-5354-b6e7-0cdbb685650c?token="), "{abertos:?}");
}

#[gpui::test]
fn clicar_no_endereco_com_token_comprido(cx: &mut TestAppContext) {
    let d = pasta_com_o_fonte();
    let token = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJ0ZXN0ZSJ9.c2VncmVkby1kZS10ZXN0ZS1jb21wcmlkbw_-";
    let vcx = janela(cx, RESPOSTA.replace("token=***", &format!("token={token}")), d.path());
    let abertos = varrer(vcx);
    let esperado = format!("http://127.0.0.1:3245/86b42d2a-4b7b-5354-b6e7-0cdbb685650c?token={token}");
    assert!(abertos.contains(&esperado), "{abertos:?}");
}
