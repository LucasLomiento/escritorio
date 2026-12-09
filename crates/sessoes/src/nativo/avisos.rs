//! Os avisos passageiros da conversa nativa (`NativoAviso`), lidos das mensagens do Claude Code:
//!
//! - `{"type": "system", "subtype": "api_retry", "attempt": 2, "max_retries": 10, "retry_delay_ms": 5000,
//!   "error_status": 529, "error": "server_error"}`: um erro da API e a próxima tentativa;
//! - `{"type": "rate_limit_event", "rate_limit_info": {"status": "rejected", "resetsAt": 1765000000, "rateLimitType":
//!   "five_hour", "utilization": 1}}`: o limite de uso (`allowed_warning` perto dele; `allowed` já liberou).
//!
//! O leitor (`protocolo.rs`) guarda o aviso e o apaga quando o turno continua: a tentativa, quando a resposta começa a
//! chegar ou o turno acaba; o limite que recusou, quando a resposta começa a chegar; o de perto do limite, na próxima
//! mensagem sua. Os nomes dos campos vêm em snake_case ou camelCase conforme a versão: os dois valem.

use nucleo::tipos::{Ms, NativoAviso};
use serde_json::{Map, Value};

use crate::js::{numero, objeto, texto};

/// O primeiro campo que existe entre os nomes dados.
fn campo<'a>(m: &'a Map<String, Value>, nomes: &[&str]) -> Option<&'a Value> {
    nomes.iter().find_map(|n| m.get(*n).filter(|v| !v.is_null()))
}

/// O erro de um `api_retry`: o código (`"server_error"`, `"rate_limit"`) ou a mensagem de um objeto, com o status HTTP
/// na frente ("529 · overloaded_error").
fn erro_da_tentativa(m: &Map<String, Value>) -> Option<String> {
    let e = campo(m, &["error", "error_type", "errorType"]);
    let txt = match e {
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Some(Value::Object(o)) => texto(o.get("type")).or_else(|| texto(o.get("message"))).map(str::to_string).or_else(|| objeto(o.get("error")).and_then(|i| texto(i.get("type")).or_else(|| texto(i.get("message")))).map(str::to_string)),
        _ => None,
    };
    let status = numero(campo(m, &["error_status", "errorStatus", "status"])).filter(|n| *n > 0.0).map(|n| n as u32);
    let txt = txt.map(|t| t.chars().take(120).collect::<String>());
    match (status, txt) {
        (Some(s), Some(t)) => Some(format!("{s} · {t}")),
        (Some(s), None) => Some(s.to_string()),
        (None, t) => t,
    }
}

/// O aviso de um `system`/`api_retry` recebido em `agora`.
pub fn de_tentativa(m: &Map<String, Value>, agora: Ms) -> NativoAviso {
    let tentativa = numero(campo(m, &["attempt", "retryAttempt", "retry_attempt"])).map(|n| n.max(1.0) as u32).unwrap_or(1);
    let maximo = numero(campo(m, &["max_retries", "maxRetries"])).filter(|n| *n >= 1.0).map(|n| n as u32);
    let espera = numero(campo(m, &["retry_delay_ms", "retryDelayMs", "retryInMs", "retry_in_ms"])).map(|n| n.max(0.0) as Ms);
    NativoAviso::Tentativa { tentativa, maximo, ate: espera.map(|e| agora + e), erro: erro_da_tentativa(m) }
}

/// Um instante dado em segundos ou em milissegundos (desde a época Unix), em ms.
fn em_ms(n: f64) -> Ms {
    if n > 100_000_000_000.0 { n as Ms } else { (n * 1000.0) as Ms }
}

/// O que um `rate_limit_event` faz com o aviso: `Some(aviso)` mostra; `None` apaga o de limite (já liberou).
pub fn de_limite(m: &Map<String, Value>) -> Option<NativoAviso> {
    let info = objeto(campo(m, &["rate_limit_info", "rateLimitInfo"])).unwrap_or(m);
    let status = texto(info.get("status")).unwrap_or("");
    let bloqueado = match status {
        "rejected" => true,
        "allowed_warning" => false,
        _ => return None,
    };
    let libera = numero(campo(info, &["resetsAt", "resets_at"])).filter(|n| *n > 0.0).map(em_ms);
    let janela = texto(campo(info, &["rateLimitType", "rate_limit_type"])).map(str::to_string);
    let uso = numero(info.get("utilization")).map(|u| if u > 1.0 { u / 100.0 } else { u }).filter(|u| *u >= 0.0);
    Some(NativoAviso::Limite { bloqueado, libera, janela, uso })
}

/// Um `rate_limit_event` chegou: o aviso de limite entra, ou sai se liberou (uma tentativa em andamento fica).
pub fn ao_limite(aviso: &mut Option<NativoAviso>, m: &Map<String, Value>) {
    match de_limite(m) {
        Some(a) => *aviso = Some(a),
        None if matches!(aviso, Some(NativoAviso::Limite { .. })) => *aviso = None,
        None => {}
    }
}

/// A resposta começou a chegar:a tentativa deu certo e o limite que recusou passou (o de perto do limite fica).
pub fn ao_continuar(aviso: &mut Option<NativoAviso>) {
    if !matches!(aviso, Some(NativoAviso::Limite { bloqueado: false, .. })) {
        *aviso = None;
    }
}

/// O turno acabou: a tentativa sai (com erro, ele já diz); o limite fica até a resposta voltar a chegar.
pub fn ao_terminar(aviso: &mut Option<NativoAviso>) {
    if matches!(aviso, Some(NativoAviso::Tentativa { .. })) {
        *aviso = None;
    }
}

/// Mensagem sua: o aviso de perto do limite sai (o próximo evento, se houver, traz de novo).
pub fn ao_enviar(aviso: &mut Option<NativoAviso>) {
    if matches!(aviso, Some(NativoAviso::Limite { bloqueado: false, .. })) {
        *aviso = None;
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    fn obj(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn tentativa_com_os_campos_do_claude_code() {
        let m = obj(json!({"type": "system", "subtype": "api_retry", "attempt": 2, "max_retries": 10, "retry_delay_ms": 5000, "error_status": 529, "error": "server_error"}));
        assert_eq!(de_tentativa(&m, 1_000), NativoAviso::Tentativa { tentativa: 2, maximo: Some(10), ate: Some(6_000), erro: Some("529 · server_error".into()) });
        // em camelCase (como o api_error do transcript), sem status, com o erro num objeto
        let m = obj(json!({"retryAttempt": 1, "maxRetries": 3, "retryInMs": 500, "error": {"type": "overloaded_error", "message": "Overloaded"}}));
        assert_eq!(de_tentativa(&m, 0), NativoAviso::Tentativa { tentativa: 1, maximo: Some(3), ate: Some(500), erro: Some("overloaded_error".into()) });
        // sem nada: a primeira, sem prazo nem erro
        assert_eq!(de_tentativa(&Map::new(), 0), NativoAviso::Tentativa { tentativa: 1, maximo: None, ate: None, erro: None });
    }

    #[test]
    fn limite_recusado_perto_e_liberado() {
        let m = obj(json!({"type": "rate_limit_event", "rate_limit_info": {"status": "rejected", "resetsAt": 1_765_000_000, "rateLimitType": "five_hour", "utilization": 1}}));
        assert_eq!(de_limite(&m), Some(NativoAviso::Limite { bloqueado: true, libera: Some(1_765_000_000_000), janela: Some("five_hour".into()), uso: Some(1.0) }));
        let m = obj(json!({"rate_limit_info": {"status": "allowed_warning", "resets_at": 1_765_000_000_000_i64, "utilization": 85}}));
        assert_eq!(de_limite(&m), Some(NativoAviso::Limite { bloqueado: false, libera: Some(1_765_000_000_000), janela: None, uso: Some(0.85) }));
        assert_eq!(de_limite(&obj(json!({"rate_limit_info": {"status": "allowed"}}))), None);
        assert_eq!(de_limite(&Map::new()), None);
    }

    #[test]
    fn o_leitor_mostra_e_apaga_o_aviso() {
        use crate::nativo::protocolo::Leitor;
        let mut l = Leitor::novo(Box::new(|| 10_000));
        let linha = |l: &mut Leitor, v: Value| {
            l.linha(&v.to_string());
        };
        linha(&mut l, json!({"type": "system", "subtype": "status", "status": "requesting"}));
        linha(&mut l, json!({"type": "system", "subtype": "api_retry", "attempt": 2, "max_retries": 10, "retry_delay_ms": 5000, "error_status": 529, "error": "server_error"}));
        assert_eq!(l.estado().aviso, Some(NativoAviso::Tentativa { tentativa: 2, maximo: Some(10), ate: Some(15_000), erro: Some("529 · server_error".into()) }));
        // a resposta começou a chegar: o turno continuou
        linha(&mut l, json!({"type": "stream_event", "event": {"type": "message_start", "message": {"id": "msg_1"}}}));
        assert_eq!(l.estado().aviso, None);
        // o limite recusou: fica depois do fim do turno (com erro) até a resposta voltar a chegar
        linha(&mut l, json!({"type": "rate_limit_event", "rate_limit_info": {"status": "rejected", "resetsAt": 1_765_000_000, "rateLimitType": "five_hour"}}));
        linha(&mut l, json!({"type": "result", "subtype": "error_during_execution", "is_error": true}));
        assert!(matches!(l.estado().aviso, Some(NativoAviso::Limite { bloqueado: true, .. })));
        linha(&mut l, json!({"type": "rate_limit_event", "rate_limit_info": {"status": "allowed"}}));
        assert_eq!(l.estado().aviso, None);
        // perto do limite: sai na próxima mensagem sua
        linha(&mut l, json!({"type": "rate_limit_event", "rate_limit_info": {"status": "allowed_warning", "utilization": 0.9}}));
        assert!(matches!(l.estado().aviso, Some(NativoAviso::Limite { bloqueado: false, .. })));
        l.enviada("oi", 0);
        assert_eq!(l.estado().aviso, None);
    }

    #[test]
    fn quando_cada_aviso_sai() {
        let tentativa = Some(NativoAviso::Tentativa { tentativa: 1, maximo: None, ate: None, erro: None });
        let recusado = Some(NativoAviso::Limite { bloqueado: true, libera: None, janela: None, uso: None });
        let perto = Some(NativoAviso::Limite { bloqueado: false, libera: None, janela: None, uso: None });
        let depois = |a: &Option<NativoAviso>, f: fn(&mut Option<NativoAviso>)| {
            let mut a = a.clone();
            f(&mut a);
            a
        };
        // a resposta chegando: a tentativa e o recusado saem; o de perto fica
        assert_eq!(depois(&tentativa, ao_continuar), None);
        assert_eq!(depois(&recusado, ao_continuar), None);
        assert_eq!(depois(&perto, ao_continuar), perto);
        // o fim do turno: só a tentativa sai
        assert_eq!(depois(&tentativa, ao_terminar), None);
        assert_eq!(depois(&recusado, ao_terminar), recusado);
        // a mensagem sua: só o de perto sai
        assert_eq!(depois(&perto, ao_enviar), None);
        assert_eq!(depois(&recusado, ao_enviar), recusado);
    }
}
