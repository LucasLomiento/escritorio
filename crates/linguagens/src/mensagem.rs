//! As mensagens do JSON-RPC 2.0 que o LSP usa: requisição (tem `id` e `method`), resposta (tem `id` e `result` ou
//! `error`) e notificação (só `method`). O servidor também faz requisições ao cliente (pedir configuração, registrar
//! capacidades…), com ids que podem ser número ou texto: a resposta volta com o mesmo id.

use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq)]
pub struct ErroResposta {
    pub codigo: i64,
    pub mensagem: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Mensagem {
    Requisicao { id: Value, metodo: String, params: Value },
    Resposta { id: Value, resultado: Result<Value, ErroResposta> },
    Notificacao { metodo: String, params: Value },
}

pub const METODO_NAO_ENCONTRADO: i64 = -32601;
/// A requisição foi cancelada pelo cliente (`$/cancelRequest`).
pub const CANCELADA: i64 = -32800;

impl Mensagem {
    pub fn ler(corpo: &[u8]) -> Option<Mensagem> {
        let v: Value = serde_json::from_slice(corpo).ok()?;
        let o = v.as_object()?;
        let metodo = o.get("method").and_then(Value::as_str).map(str::to_string);
        let params = o.get("params").cloned().unwrap_or(Value::Null);
        match (o.get("id"), metodo) {
            (Some(id), Some(metodo)) => Some(Mensagem::Requisicao { id: id.clone(), metodo, params }),
            (None, Some(metodo)) => Some(Mensagem::Notificacao { metodo, params }),
            (Some(id), None) => {
                let resultado = match o.get("error") {
                    Some(e) if !e.is_null() => Err(ErroResposta {
                        codigo: e.get("code").and_then(Value::as_i64).unwrap_or(0),
                        mensagem: e.get("message").and_then(Value::as_str).unwrap_or("").to_string(),
                    }),
                    _ => Ok(o.get("result").cloned().unwrap_or(Value::Null)),
                };
                Some(Mensagem::Resposta { id: id.clone(), resultado })
            }
            (None, None) => None,
        }
    }

    pub fn para_json(&self) -> Vec<u8> {
        let v = match self {
            Mensagem::Requisicao { id, metodo, params } => json!({"jsonrpc": "2.0", "id": id, "method": metodo, "params": params}),
            Mensagem::Notificacao { metodo, params } => json!({"jsonrpc": "2.0", "method": metodo, "params": params}),
            Mensagem::Resposta { id, resultado: Ok(r) } => json!({"jsonrpc": "2.0", "id": id, "result": r}),
            Mensagem::Resposta { id, resultado: Err(e) } => {
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": e.codigo, "message": e.mensagem}})
            }
        };
        serde_json::to_vec(&v).unwrap_or_default()
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn le_os_tres_tipos() {
        let r = Mensagem::ler(br#"{"jsonrpc":"2.0","id":7,"result":{"ok":true}}"#).unwrap();
        assert_eq!(r, Mensagem::Resposta { id: json!(7), resultado: Ok(json!({"ok": true})) });
        let e = Mensagem::ler(br#"{"jsonrpc":"2.0","id":8,"error":{"code":-32800,"message":"cancelada"}}"#).unwrap();
        assert_eq!(e, Mensagem::Resposta { id: json!(8), resultado: Err(ErroResposta { codigo: CANCELADA, mensagem: "cancelada".into() }) });
        let q = Mensagem::ler(br#"{"jsonrpc":"2.0","id":"abc","method":"workspace/configuration","params":{"items":[]}}"#).unwrap();
        assert!(matches!(q, Mensagem::Requisicao { ref id, ref metodo, .. } if id == &json!("abc") && metodo == "workspace/configuration"));
        let n = Mensagem::ler(br#"{"jsonrpc":"2.0","method":"$/progress","params":{"token":1}}"#).unwrap();
        assert!(matches!(n, Mensagem::Notificacao { ref metodo, .. } if metodo == "$/progress"));
        // resposta com result nulo continua sendo resposta (shutdown responde null)
        let s = Mensagem::ler(br#"{"jsonrpc":"2.0","id":2,"result":null}"#).unwrap();
        assert_eq!(s, Mensagem::Resposta { id: json!(2), resultado: Ok(Value::Null) });
        assert!(Mensagem::ler(b"nada").is_none());
    }

    #[test]
    fn ida_e_volta() {
        for m in [
            Mensagem::Requisicao { id: json!(1), metodo: "initialize".into(), params: json!({"a": 1}) },
            Mensagem::Notificacao { metodo: "initialized".into(), params: json!({}) },
            Mensagem::Resposta { id: json!("x"), resultado: Ok(Value::Null) },
            Mensagem::Resposta { id: json!(3), resultado: Err(ErroResposta { codigo: METODO_NAO_ENCONTRADO, mensagem: "não".into() }) },
        ] {
            assert_eq!(Mensagem::ler(&m.para_json()), Some(m));
        }
    }
}
