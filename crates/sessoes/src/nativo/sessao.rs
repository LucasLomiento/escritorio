//! Uma sessão nativa no app: lê as linhas do Claude ([`super::protocolo`]), manda o que a interface pede (mensagem,
//! interromper, modo, modelo) e liga os pedidos de permissão ao registro ([`crate::permissoes`]): o pedido aparece no
//! rodapé da conversa, na gaveta do agente e nos avisos, e a decisão volta para cá e daqui para o Claude. Port de
//! `nativo/sessao.ts`; no lugar do SSE, [`crate::Evento::Estado`]. O modo, o Remote Control, o modelo e o esforço da
//! conversa ficam anotados na [`Memoria`] (voltam ao reabrir).

use std::collections::{BTreeSet, HashMap};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use nucleo::tipos::{Ms, NativoEstado, NativoNaFila};
use serde_json::{Value, json};

use super::protocolo::{
    ESFORCOS, Efeito, FILA_MAX, ID_AJUSTES, ID_ESFORCO, ID_INICIO, ID_MODELO, ID_MODO, ID_REMOTO_DESLIGAR, ID_REMOTO_LIGAR, ID_RENOMEAR, Imagem, Leitor, PedidoNativo, TIPOS_IMAGEM, mensagem_do_usuario, pedido_ajustes, pedido_de_controle,
    pedido_esforco, pedido_remoto, pedido_renomear, resposta_da_decisao, resposta_de_controle, uuid_novo,
};
use super::perguntas::{ID_PERGUNTA, Pergunta};
use super::protocolo::DecisaoTomada;
use crate::eventos::{Evento, Eventos};
use crate::js::{len16, trim};
use crate::memoria::{AjustesDaConversa, Memoria, modelo_valido, modo_valido};
use crate::permissoes::{Desfecho, Dono, PedidoDaSessao, Registrado, Registro};
use crate::processo::{Erro, Processo};

pub const TEXTO_MAX: usize = 100_000;
pub const IMAGENS_MAX: usize = 8;
/// Uma imagem em base64 (≈ 7,5 MB de arquivo).
pub const IMAGEM_MAX: usize = 10 * 1024 * 1024;

fn validar_imagens(imagens: Vec<Imagem>) -> Result<Vec<Imagem>, Erro> {
    if imagens.len() > IMAGENS_MAX {
        return Err(Erro::novo(400, tr!("imagens inválidas")));
    }
    for i in &imagens {
        let ok = TIPOS_IMAGEM.contains(&i.media_type.as_str())
            && !i.data.is_empty()
            && i.data.len() <= IMAGEM_MAX
            && i.data.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='));
        if !ok {
            return Err(Erro::novo(400, tr!("imagem inválida (PNG, JPEG, GIF ou WebP, até 7 MB)")));
        }
    }
    Ok(imagens)
}

pub struct SessaoNativa {
    pub leitor: Leitor,
    resto: String,
    seq: u64,
    /// request_id do Claude → id do pedido no registro.
    registrados: HashMap<String, String>,
    /// Pedidos que o registro ainda não aceitou (sem o id da sessão ainda, ou pedidos demais).
    a_registrar: BTreeSet<String>,
    fechada: bool,
    proc: Arc<dyn Processo>,
    pty: String,
    agente: String,
    cwd: String,
    registro: Arc<Mutex<Registro>>,
    eventos: Eventos,
    agora: Arc<dyn Fn() -> Ms + Send + Sync>,
    memoria: Arc<Memoria>,
    /// O que lembrar desta conversa: os ajustes com que ela abriu (o que veio da conversa de origem, numa cópia), o
    /// modelo e o esforço escolhidos aqui e o modo e o Remote Control que o Claude Code confirmou.
    lembrar: AjustesDaConversa,
    /// O último anotado na memória (a sessão e os ajustes), para não gravar o mesmo de novo.
    anotado: Option<(String, AjustesDaConversa)>,
    /// O modelo ou o esforço pedidos e ainda sem resposta, pelo id do pedido: só entram no `lembrar` quando o Claude
    /// Code aceita (recusado, nada muda na memória).
    ajustes_pedidos: Vec<(String, AjustesDaConversa)>,
    /// As perguntas sem resposta ainda, pelo id do pedido: quem espera cada uma.
    perguntas: HashMap<String, Sender<Result<Value, String>>>,
}

impl SessaoNativa {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn nova(
        proc: Arc<dyn Processo>,
        pty: String,
        agente: String,
        cwd: String,
        registro: Arc<Mutex<Registro>>,
        eventos: Eventos,
        agora: Arc<dyn Fn() -> Ms + Send + Sync>,
        memoria: Arc<Memoria>,
        abertura: AjustesDaConversa,
    ) -> SessaoNativa {
        let relogio = agora.clone();
        SessaoNativa {
            leitor: Leitor::novo(Box::new(move || relogio())),
            resto: String::new(),
            seq: 0,
            registrados: HashMap::new(),
            a_registrar: BTreeSet::new(),
            fechada: false,
            proc,
            pty,
            agente,
            cwd,
            registro,
            eventos,
            agora,
            memoria,
            lembrar: AjustesDaConversa { em: 0, ..abertura },
            anotado: None,
            ajustes_pedidos: Vec::new(),
            perguntas: HashMap::new(),
        }
    }

    /// Pede ao Claude os comandos, os modelos e o modo (a resposta vai para o estado).
    pub fn iniciar(&mut self) {
        self.mandar(&pedido_de_controle(ID_INICIO, json!({"subtype": "initialize", "hooks": null})));
    }

    /// Saída do Claude (pedaços quaisquer: junta em linhas).
    pub fn dados(&mut self, pedaco: &str) {
        self.resto.push_str(pedaco);
        let mut mudou = false;
        while let Some(i) = self.resto.find('\n') {
            let linha: String = self.resto.drain(..=i).collect();
            let linha = &linha[..linha.len() - 1];
            if trim(linha).is_empty() {
                continue;
            }
            for e in self.leitor.linha(linha) {
                self.efeito(e);
            }
            mudou = true;
        }
        if mudou {
            self.tentar_de_novo();
            self.anotar();
            self.avisar();
        }
    }

    pub fn estado(&self) -> NativoEstado {
        self.leitor.estado()
    }

    pub fn encerrada(&self) -> bool {
        self.leitor.encerrado.is_some()
    }

    /// Mensagem sua ao Claude (com ele trabalhando, fica na fila até ele ler).
    pub fn enviar(&mut self, texto: &str, imagens: Vec<Imagem>) -> Result<NativoNaFila, Erro> {
        self.vivo()?;
        if len16(texto) > TEXTO_MAX || texto.contains('\0') {
            return Err(Erro::novo(400, tr!("mensagem inválida")));
        }
        let lista = validar_imagens(imagens)?;
        let t = texto.replace("\r\n", "\n").replace('\r', "\n");
        if trim(&t).is_empty() && lista.is_empty() {
            return Err(Erro::novo(400, tr!("mensagem vazia")));
        }
        // a fila cheia: a mensagem não sai (fica na caixa, e a pessoa vê por quê)
        if self.leitor.fila.len() >= FILA_MAX {
            return Err(Erro::novo(429, trf!("A fila já tem {n} mensagens esperando: espere o Claude ler algumas.", n = FILA_MAX)));
        }
        // o uuid volta no replay: é por ele que a mensagem sai da fila
        let uuid = uuid_novo();
        let mut msg = mensagem_do_usuario(&t, &lista);
        msg["uuid"] = Value::String(uuid.clone());
        self.mandar(&msg);
        let item = self.leitor.enviada_com_uuid(&t, lista.len() as u32, Some(&uuid));
        // "/model sonnet" e "/effort high" digitados valem como a escolha no seletor
        if let Some(d) = escolha_digitada(&t) {
            self.lembrar.modelo = d.modelo.or(self.lembrar.modelo.take());
            self.lembrar.esforco = d.esforco.or(self.lembrar.esforco.take());
            self.anotar();
        }
        self.avisar();
        Ok(item)
    }

    /// Esc: para o que ele está fazendo (a mensagem na fila continua).
    pub fn interromper(&mut self) -> Result<(), Erro> {
        self.vivo()?;
        let id = self.novo_id("parar");
        self.mandar(&pedido_de_controle(&id, json!({"subtype": "interrupt"})));
        Ok(())
    }

    /// Pede outro modo de permissão. A tela já mostra o novo; se o Claude Code recusar, volta ao de antes (e a
    /// memória da conversa, ao que valeu).
    pub fn mudar_modo(&mut self, modo: &str) -> Result<(), Erro> {
        self.vivo()?;
        let Some(modo) = modo_valido(modo) else {
            return Err(Erro::novo(400, tr!("modo desconhecido")));
        };
        self.seq += 1;
        let id = format!("{ID_MODO}{}", self.seq);
        self.mandar(&pedido_de_controle(&id, json!({"subtype": "set_permission_mode", "mode": modo})));
        self.leitor.modo_pedido(&id, modo);
        self.anotar();
        self.avisar();
        Ok(())
    }

    pub fn mudar_modelo(&mut self, modelo: &str) -> Result<(), Erro> {
        self.vivo()?;
        if !modelo_valido(modelo) {
            return Err(Erro::novo(400, tr!("modelo inválido")));
        }
        self.seq += 1;
        let id = format!("{ID_MODELO}{}", self.seq);
        self.mandar(&pedido_de_controle(&id, json!({"subtype": "set_model", "model": modelo})));
        self.leitor.modelo_pedido(&id, modelo);
        // lembrado quando o Claude Code aceitar; o "default" do seletor é o padrão do Claude Code: nada a lembrar
        // (texto vazio: apaga o lembrado)
        let modelo = if modelo == "default" { String::new() } else { modelo.to_string() };
        self.ajuste_pedido(id, AjustesDaConversa { modelo: Some(modelo), ..Default::default() });
        self.avisar();
        Ok(())
    }

    /// Muda o esforço só desta sessão (`apply_flag_settings`, como o `--effort`): nada é gravado no `~/.claude`.
    pub fn mudar_esforco(&mut self, nivel: &str) -> Result<(), Erro> {
        self.vivo()?;
        if !ESFORCOS.contains(&nivel) {
            return Err(Erro::novo(400, tr!("esforço desconhecido")));
        }
        self.seq += 1;
        let id = format!("{ID_ESFORCO}{}", self.seq);
        self.mandar(&pedido_esforco(&id, nivel));
        self.leitor.esforco_pedido(&id, nivel);
        // lembrado quando o Claude Code aceitar
        self.ajuste_pedido(id, AjustesDaConversa { esforco: Some(nivel.to_string()), ..Default::default() });
        self.avisar();
        Ok(())
    }

    /// Guarda o modelo ou o esforço pedido até a resposta (os mais antigos sem resposta saem).
    fn ajuste_pedido(&mut self, id: String, d: AjustesDaConversa) {
        self.ajustes_pedidos.push((id, d));
        if self.ajustes_pedidos.len() > 16 {
            self.ajustes_pedidos.remove(0);
        }
    }

    /// Pede as configurações em uso (a resposta traz o esforço).
    fn pedir_ajustes(&mut self) {
        if self.fechada || self.leitor.encerrado.is_some() {
            return;
        }
        self.seq += 1;
        let id = format!("{ID_AJUSTES}{}", self.seq);
        self.mandar(&pedido_ajustes(&id));
    }

    /// Liga (com o nome da sessão) ou desliga o Remote Control: o Claude Code conecta com claude.ai/code e devolve o
    /// link da sessão (no estado). O app não chama serviço nenhum.
    pub fn controle_remoto(&mut self, ligar: bool, nome: Option<&str>) -> Result<(), Erro> {
        self.vivo()?;
        self.seq += 1;
        let id = format!("{}{}", if ligar { ID_REMOTO_LIGAR } else { ID_REMOTO_DESLIGAR }, self.seq);
        self.mandar(&pedido_remoto(&id, ligar, nome));
        self.leitor.remoto_pedido(ligar);
        self.anotar();
        self.avisar();
        Ok(())
    }

    /// O Remote Control está ligado (ou ligando) e sem erro.
    pub fn remoto_ligado(&self) -> bool {
        self.leitor.remoto.as_ref().is_some_and(|r| r.erro.is_none())
    }

    /// Renomeia a conversa no Claude Code (`rename_session`): ele grava o nome e o leva ao Remote Control.
    pub fn renomear(&mut self, titulo: &str) -> Result<(), Erro> {
        self.vivo()?;
        if trim(titulo).is_empty() {
            return Err(Erro::novo(400, tr!("nome inválido")));
        }
        self.seq += 1;
        let id = format!("{ID_RENOMEAR}{}", self.seq);
        self.mandar(&pedido_renomear(&id, titulo));
        Ok(())
    }

    /// Faz uma pergunta ao Claude Code ([`Pergunta`]): o id dela e por onde chega a resposta (fechado sem resposta: o
    /// processo saiu).
    pub(crate) fn perguntar(&mut self, p: &Pergunta) -> Result<(String, Receiver<Result<Value, String>>), Erro> {
        self.vivo()?;
        // o id não se repete nem com o app reaberto: uma resposta atrasada não cai noutra pergunta
        let id = format!("{ID_PERGUNTA}{}", uuid_novo());
        let (tx, rx) = channel();
        self.perguntas.insert(id.clone(), tx);
        self.mandar(&pedido_de_controle(&id, p.pedido()));
        Ok((id, rx))
    }

    /// Ninguém espera mais a resposta desta pergunta: o Claude Code também pode parar.
    pub(crate) fn desistir(&mut self, id: &str) {
        if self.perguntas.remove(id).is_some() && self.leitor.encerrado.is_none() {
            self.mandar(&json!({"type": "control_cancel_request", "request_id": id}));
        }
    }

    /// O processo saiu: tira os pedidos do Escritório e avisa a interface.
    pub fn saiu(&mut self, code: i32) {
        let ids: Vec<String> = self.registrados.drain().map(|(_, id)| id).collect();
        if !ids.is_empty() {
            let mut reg = self.registro.lock().unwrap_or_else(|e| e.into_inner());
            for id in ids {
                reg.cancelar(&id);
            }
        }
        self.a_registrar.clear();
        self.perguntas.clear();
        self.leitor.saiu(code);
        self.avisar();
    }

    /// App fechando: a sessão continua no guardião.
    pub fn soltar(&mut self) {
        self.fechada = true;
    }

    /// Decisão do Escritório (ou o pedido saiu do registro sem decisão).
    pub(crate) fn decidido(&mut self, request_id: &str, d: Desfecho) {
        self.registrados.remove(request_id);
        let Some(pedido) = self.leitor.pedidos.get(request_id).cloned() else { return };
        if self.fechada {
            return;
        }
        if let Desfecho::Decidido(t) = d {
            let r = resposta_da_decisao(&t, &pedido);
            self.responder(&pedido, r);
            // o plano aprovado já leva o modo novo (setMode): a tela mostra até o Claude Code dizer o de verdade
            if let DecisaoTomada::AprovarPlano { modo } = t {
                self.leitor.modo = modo;
                self.anotar();
                self.avisar();
            }
        }
        // Liberado (cancelado ou encerrando): o Claude cancelou, ou o app fecha; nada a responder.
    }

    /// Tenta de novo os pedidos que o registro ainda não aceitou.
    pub(crate) fn tentar_de_novo(&mut self) {
        let ids: Vec<String> = self.a_registrar.iter().cloned().collect();
        for id in ids {
            if self.leitor.pedidos.contains_key(&id) {
                self.registrar(&id);
            } else {
                self.a_registrar.remove(&id);
            }
        }
    }

    // ---------------------------------------------------------------- internos

    fn vivo(&self) -> Result<(), Erro> {
        if self.leitor.encerrado.is_some() {
            return Err(Erro::novo(409, tr!("a sessão já foi encerrada")));
        }
        Ok(())
    }

    fn novo_id(&mut self, tipo: &str) -> String {
        self.seq += 1;
        format!("escritorio-{tipo}-{}", self.seq)
    }

    fn mandar(&self, msg: &Value) {
        let mut s = msg.to_string();
        s.push('\n');
        self.proc.escrever(&s);
    }

    fn efeito(&mut self, e: Efeito) {
        match e {
            Efeito::Pedido(p) => self.registrar(&p.request_id),
            Efeito::Cancelado(request_id) => {
                self.a_registrar.remove(&request_id);
                if let Some(id) = self.registrados.remove(&request_id) {
                    self.registro.lock().unwrap_or_else(|e| e.into_inner()).cancelar(&id);
                }
            }
            Efeito::FimDoTurno => {}
            Efeito::PedirAjustes => self.pedir_ajustes(),
            Efeito::AjusteAceito(id) => {
                if let Some(k) = self.ajustes_pedidos.iter().position(|(i, _)| *i == id) {
                    let (_, d) = self.ajustes_pedidos.remove(k);
                    self.lembrar.modelo = d.modelo.or(self.lembrar.modelo.take());
                    self.lembrar.esforco = d.esforco.or(self.lembrar.esforco.take());
                }
                self.pedir_ajustes();
            }
            Efeito::Mandar(msg) => {
                if !self.fechada {
                    self.mandar(&msg);
                }
            }
            Efeito::Respondida { id, resposta } => {
                if let Some(quem) = self.perguntas.remove(&id) {
                    let _ = quem.send(resposta);
                }
            }
        }
    }

    /// Põe o pedido no registro de permissões (sem o id da sessão ainda: tenta de novo na próxima linha).
    fn registrar(&mut self, request_id: &str) {
        if self.registrados.contains_key(request_id) {
            return;
        }
        let Some(pedido) = self.leitor.pedidos.get(request_id).cloned() else { return };
        let Some(session_id) = self.leitor.session_id.clone() else {
            self.a_registrar.insert(request_id.to_string());
            return;
        };
        let req = PedidoDaSessao {
            session_id,
            tool: pedido.tool.clone(),
            input: pedido.input.clone(),
            suggestions: pedido.suggestions.clone(),
            agent_id: pedido.agent_id.clone(),
            cwd: Some(self.cwd.clone()),
            agente: self.agente.clone(),
        };
        let dono = Dono { pty: self.pty.clone(), request_id: request_id.to_string() };
        let r = self.registro.lock().unwrap_or_else(|e| e.into_inner()).registrar(&req, dono, (self.agora)());
        match r {
            Registrado::Id(id) => {
                self.a_registrar.remove(request_id);
                self.registrados.insert(request_id.to_string(), id);
            }
            Registrado::FerramentaNaoSuportada => {
                self.responder(&pedido, json!({"behavior": "deny", "message": tr!("O Office não conseguiu mostrar esta pergunta. Pergunte de outro jeito, em texto.")}));
            }
            Registrado::Invalido => {
                self.responder(&pedido, json!({"behavior": "deny", "message": tr!("O Office não conseguiu mostrar este pedido.")}));
            }
            Registrado::Demais => {
                self.a_registrar.insert(request_id.to_string());
            }
        }
    }

    fn responder(&mut self, pedido: &PedidoNativo, resposta: Value) {
        self.leitor.pedidos.remove(&pedido.request_id);
        self.a_registrar.remove(&pedido.request_id);
        self.mandar(&resposta_de_controle(&pedido.request_id, resposta));
        self.avisar();
    }

    fn avisar(&self) {
        self.eventos.emitir(Evento::Estado { id: self.pty.clone() });
    }

    /// Anota na memória o que a conversa tem agora (quando o id da sessão já é conhecido): o modo e o Remote Control só
    /// depois de o Claude Code dizer o modo de verdade, e nada depois de o processo sair (não é o fim da conversa).
    fn anotar(&mut self) {
        let Some(sessao) = self.leitor.session_id.clone() else { return };
        if self.fechada || self.leitor.encerrado.is_some() {
            return;
        }
        if self.leitor.iniciado {
            if let Some(m) = modo_valido(&self.leitor.modo) {
                self.lembrar.modo = Some(m.to_string());
            }
            // ligado com o link, ou desligado; conectando ou com erro, fica o que era
            match &self.leitor.remoto {
                Some(r) if r.url.is_some() => self.lembrar.remoto = Some(true),
                None => self.lembrar.remoto = Some(false),
                Some(_) => {}
            }
        }
        if self.anotado.as_ref().is_some_and(|(s, a)| *s == sessao && *a == self.lembrar) {
            return;
        }
        self.memoria.mudar(&sessao, &self.lembrar, (self.agora)());
        self.anotado = Some((sessao, self.lembrar.clone()));
    }
}

/// O modelo ou o esforço de um comando digitado (`/model sonnet`, `/effort high`).
fn escolha_digitada(texto: &str) -> Option<AjustesDaConversa> {
    let mut partes = trim(texto).split_whitespace();
    let (cmd, arg) = (partes.next()?, partes.next()?);
    if partes.next().is_some() {
        return None;
    }
    match cmd {
        "/model" if modelo_valido(arg) => Some(AjustesDaConversa { modelo: Some(if arg == "default" { String::new() } else { arg.to_string() }), ..Default::default() }),
        "/effort" if ESFORCOS.contains(&arg) => Some(AjustesDaConversa { esforco: Some(arg.to_string()), ..Default::default() }),
        _ => None,
    }
}
