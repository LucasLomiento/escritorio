//! Os agentes como jogadores na janela: a gaveta com o jogador de corpo inteiro (e o timer da animação, que para
//! quando ele some), o editor do personagem com as peças do uniforme e a volta às pessoas pelas preferências.

use super::testes_arrasto::{janela, snapshot};
use super::*;
use crate::ide::testes_arrasto::{pasta_com, redesenhar};
use crate::preferencias::Preferencias;
use gpui::{TestAppContext, VisualTestContext};

fn estilo(vcx: &mut VisualTestContext, valor: &str) {
    let valor = valor.to_string();
    // direto no global (sem gravar: a pasta de dados é de todos os testes)
    vcx.update(|_, cx| {
        let p = Preferencias { estilo_agentes: valor, ..Preferencias::global(cx).clone() };
        cx.set_global(p);
    });
    redesenhar(vcx);
}

fn tem(vcx: &mut VisualTestContext, id: &'static str) -> bool {
    vcx.debug_bounds(id).is_some()
}

#[test]
fn gaveta_e_editor_com_o_jogador_e_de_volta_as_pessoas() {
    let pasta = pasta_com(&["a.txt"]);
    let mut s = snapshot(pasta.path(), &["ag1"]);
    s.agents[0].status = AgentStatus::Working;
    let mut cx = TestAppContext::single();
    let (p, vcx) = janela(&mut cx, s, Lugar::Embaixo);
    estilo(vcx, "jogadores");

    // a gaveta do agente: o jogador de corpo inteiro (72x102) e o timer andando
    p.update(vcx, |p, cx| {
        p.gaveta = Some("ag1".into());
        cx.notify();
    });
    redesenhar(vcx);
    assert!(tem(vcx, "gaveta-jogador") && !tem(vcx, "gaveta-avatar"));
    let caixa = vcx.debug_bounds("gaveta-jogador").unwrap();
    assert!(caixa.size.height > caixa.size.width, "o corpo inteiro é mais alto que largo: {caixa:?}");
    assert!(p.read_with(vcx, |p, _| p.animacao_jogador.is_some()));
    assert_eq!(p.read_with(vcx, |p, _| p.jogador_visto.map(|(j, _)| j)), Some(arte::Jogada::Rebatendo));

    // o editor do personagem: a prévia e só as peças do uniforme (as chaves de sempre)
    p.update_in(vcx, |p, w, cx| p.alternar_personagem("ag1", w, cx));
    redesenhar(vcx);
    assert!(tem(vcx, "char-previa"));
    assert!(tem(vcx, "char:accessory:glasses") && !tem(vcx, "char:accessory:cap"));
    assert!(!tem(vcx, "char:topStyle:tshirt") && !tem(vcx, "char:bottomStyle:pants"));
    // escolher a cor da camisa muda a peça "top" (o mesmo JSON das pessoas)
    p.update(vcx, |p, cx| {
        let e = p.personagem.as_mut().unwrap();
        let cor = arte::editor::opcoes(&e.rascunho, "top").into_iter().find(|c| *c != e.rascunho.top).unwrap();
        e.escolher("top", &cor);
        let (_, _, pecas) = e.pedido(cx);
        assert_eq!(pecas.get("top").and_then(|v| v.as_str()), Some(cor.as_str()));
    });

    // pessoas: o busto de antes, o editor com todas as peças
    estilo(vcx, "pessoas");
    assert!(tem(vcx, "gaveta-avatar") && !tem(vcx, "gaveta-jogador"));
    assert!(tem(vcx, "char:topStyle:tshirt") && tem(vcx, "char:accessory:cap"));

    // a gaveta sem jogador: o timer para sozinho
    vcx.executor().advance_clock(std::time::Duration::from_secs(3));
    vcx.run_until_parked();
    assert!(p.read_with(vcx, |p, _| p.animacao_jogador.is_none()));
}
