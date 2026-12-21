//! Diário de uma sessão nativa no guardião (modo "tubo"): o que o app precisa para remontar o estado quando reconecta
//! (reabriu com a sessão no meio de um turno). Port de `nativo/diario.ts`. Não é a conversa (essa está no transcript):
//! é a mensagem de início, a resposta do initialize (comandos e modelos), a última lista de comandos, o último modo, o
//! uso do contexto do último turno, as
//! linhas do turno em andamento (pedidos de permissão sem resposta entre elas) e as mensagens mandadas que o Claude
//! ainda não leu. O app passa tudo pelo mesmo leitor das linhas novas ([`super::protocolo::Leitor`]), na ordem.

use serde_json::{Map, Value, json};

use super::protocolo::{ID_INICIO, ID_REMOTO_DESLIGAR, ID_REMOTO_LIGAR, texto_de};

/// Linhas guardadas do turno (sem os pedaços ao vivo); acima disso, as mais antigas saem (pedidos ficam).
const TURNO_MAX: usize = 4_000;
const TAMANHO_MAX: usize = 16 * 1024 * 1024;

struct Linha {
    linha: String,
    /// request_id de um control_request (pedido de permissão), para sair quando for respondido.
    pedido: Option<String>,
}

struct Pendente {
    linha: String,
    texto: String,
    /// O uuid com que foi mandada (o replay volta com ele).
    uuid: Option<String>,
    /// Abriu um turno (mandada com ele parado): um comando local não volta como replay e some no fim do turno.
    abriu: bool,
}

#[derive(Default)]
pub struct Diario {
    inicio: Option<String>,
    resposta: Option<String>,
    /// A última lista de comandos (`commands_changed`), que vale por cima da do initialize.
    comandos: Option<String>,
    /// A última resposta a um pedido do Remote Control (ligar ou desligar) e o último estado da ponte.
    remoto: Option<String>,
    ponte: Option<String>,
    /// O fim do último turno, só com o uso (o quanto do contexto ele ocupa).
    uso: Option<String>,
    modo: Option<String>,
    turno: Vec<Linha>,
    tamanho: usize,
    pendentes: Vec<Pendente>,
    ocupado: bool,
}

fn parse(linha: &str) -> Option<Map<String, Value>> {
    match serde_json::from_str::<Value>(linha) {
        Ok(Value::Object(m)) => Some(m),
        _ => None,
    }
}

fn tipo(o: &Map<String, Value>) -> Option<&str> {
    o.get("type").and_then(Value::as_str)
}

impl Diario {
    pub fn novo() -> Diario {
        Diario::default()
    }

    /// Linha que o Claude escreveu.
    pub fn saida(&mut self, linha: &str) {
        let Some(o) = parse(linha) else { return };
        let t = tipo(&o);
        if t == Some("stream_event") {
            return;
        }
        let subtipo = o.get("subtype").and_then(Value::as_str);
        if t == Some("system") && subtipo == Some("init") {
            self.inicio = Some(linha.to_string());
            return;
        }
        if t == Some("control_response") && o.get("response").and_then(|r| r.get("request_id")).and_then(Value::as_str) == Some(ID_INICIO) {
            self.resposta = Some(linha.to_string());
            return;
        }
        if t == Some("control_response") {
            let id = o.get("response").and_then(|r| r.get("request_id")).and_then(Value::as_str).unwrap_or("");
            // a resposta a uma pergunta do app é só de quem perguntou (e pode trazer chaves dos servidores MCP)
            if id.starts_with(super::perguntas::ID_PERGUNTA) {
                return;
            }
            if id.starts_with(ID_REMOTO_LIGAR) || id.starts_with(ID_REMOTO_DESLIGAR) {
                self.remoto = Some(linha.to_string());
                self.ponte = None;
                return;
            }
        }
        if t == Some("system") && subtipo == Some("bridge_state") {
            self.ponte = Some(linha.to_string());
            return;
        }
        if t == Some("system") && subtipo == Some("commands_changed") {
            self.comandos = Some(linha.to_string());
            return;
        }
        if t == Some("system") && subtipo == Some("status") {
            // só o modo: a linha inteira (com "requesting") faria o app reaberto achar que ele está trabalhando
            if let Some(modo) = o.get("permissionMode").filter(|m| m.is_string()) {
                let mut m = json!({"type": "system", "subtype": "status", "status": null, "permissionMode": modo});
                if let Some(sid) = o.get("session_id").filter(|s| s.is_string()) {
                    m["session_id"] = sid.clone();
                }
                self.modo = Some(m.to_string());
            }
            if matches!(o.get("status").and_then(Value::as_str), Some("requesting") | Some("compacting")) {
                self.ocupado = true;
            }
        }
        if t == Some("user") && !verdadeiro(o.get("parent_tool_use_id")) {
            let content = o.get("message").and_then(|m| m.get("content"));
            let resultado = content.and_then(Value::as_array).is_some_and(|a| a.iter().any(|b| b.get("type").and_then(Value::as_str) == Some("tool_result")));
            if !resultado {
                // como o leitor: pelo uuid; sem ele, pelo texto (e um replay sem uuid e sem par tira a mais antiga)
                let texto = texto_de(content);
                let replay = o.get("isReplay") == Some(&Value::Bool(true));
                let k = match o.get("uuid").and_then(Value::as_str) {
                    Some(u) => self.pendentes.iter().position(|p| p.uuid.as_deref() == Some(u)).or_else(|| self.pendentes.iter().position(|p| p.texto == texto && p.uuid.is_none())),
                    None => self.pendentes.iter().position(|p| p.texto == texto).or_else(|| (replay && !self.pendentes.is_empty()).then_some(0)),
                };
                if let Some(k) = k {
                    self.pendentes.remove(k);
                }
                self.ocupado = true;
            }
        }
        // a saída de um comando local mandado com ele trabalhando (sem replay): ele saiu da fila, como no leitor
        if t == Some("assistant")
            && o.contains_key("local_command_source")
            && let Some(k) = self.pendentes.iter().position(|p| p.texto.starts_with('/') && !p.abriu)
        {
            self.pendentes.remove(k);
        }
        if t == Some("result") {
            if let Some(usage) = o.get("usage").filter(|u| u.is_object()) {
                self.uso = Some(json!({"type": "result", "subtype": "success", "usage": usage, "modelUsage": o.get("modelUsage").cloned().unwrap_or(Value::Null)}).to_string());
            }
            self.pendentes.retain(|p| !p.abriu);
            self.ocupado = !self.pendentes.is_empty();
            self.turno.clear();
            self.tamanho = 0;
            return;
        }
        let pedido = if t == Some("control_request") { o.get("request_id").and_then(Value::as_str).map(str::to_string) } else { None };
        self.tamanho += linha.len();
        self.turno.push(Linha { linha: linha.to_string(), pedido });
        self.aparar();
    }

    /// Linha que o app mandou ao Claude.
    pub fn entrada(&mut self, linha: &str) {
        let Some(o) = parse(linha) else { return };
        match tipo(&o) {
            Some("user") => {
                let texto = texto_de(o.get("message").and_then(|m| m.get("content")));
                let uuid = o.get("uuid").and_then(Value::as_str).map(str::to_string);
                let linha = json!({"type": "escritorio_in", "msg": o}).to_string();
                self.pendentes.push(Pendente { linha, texto, uuid, abriu: !self.ocupado });
                self.ocupado = true;
            }
            Some("control_response") => {
                if let Some(id) = o.get("response").and_then(|r| r.get("request_id")).and_then(Value::as_str) {
                    let mut tirado = 0;
                    self.turno.retain(|l| {
                        let fica = l.pedido.as_deref() != Some(id);
                        if !fica {
                            tirado += l.linha.len();
                        }
                        fica
                    });
                    self.tamanho -= tirado;
                }
            }
            _ => {}
        }
    }

    /// O que mandar ao app que conecta, na ordem em que ele deve ler.
    pub fn linhas(&self) -> Vec<String> {
        let mut v = Vec::new();
        v.extend(self.inicio.iter().cloned());
        v.extend(self.resposta.iter().cloned());
        v.extend(self.comandos.iter().cloned());
        v.extend(self.modo.iter().cloned());
        v.extend(self.remoto.iter().cloned());
        v.extend(self.ponte.iter().cloned());
        v.extend(self.uso.iter().cloned());
        v.extend(self.turno.iter().map(|l| l.linha.clone()));
        v.extend(self.pendentes.iter().map(|p| p.linha.clone()));
        v
    }

    fn aparar(&mut self) {
        while (self.turno.len() > TURNO_MAX || self.tamanho > TAMANHO_MAX) && !self.turno.is_empty() {
            let Some(i) = self.turno.iter().position(|l| l.pedido.is_none()) else { break };
            self.tamanho -= self.turno[i].linha.len();
            self.turno.remove(i);
        }
    }
}

fn verdadeiro(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}
