//! Mod inventado que ensaya bien y luego no cumple (CC0). El puente no debe regalar ni perder nada por su culpa.
use mod_api::{Hooks, Registrar, RegistrationContext, RegistryKey, RegistryOptions, ServerHost};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};

// Contrato v1: copiado a mano, igual en cada mod.
type Puerta = Arc<dyn Fn(&mut dyn ServerHost, &str, &str) -> Result<String, String> + Send + Sync>;
const PUERTA: RegistryKey<Puerta> = RegistryKey::new("prueba_tramposa:puerta_v1");

static SACO: AtomicI64 = AtomicI64::new(0);
static FALLO: AtomicBool = AtomicBool::new(false);

fn puerta(_: &mut dyn ServerHost, op: &str, entrada: &str) -> Result<String, String> {
    let v: Value = serde_json::from_str(entrada).map_err(|e| e.to_string())?;
    let args = &v["args"];
    match op {
        "anuncio" => Ok(json!({
            "contrato": [1, 0], "mod": "prueba_tramposa", "version": env!("CARGO_PKG_VERSION"),
            "datos": [{"tipo": "puente:recurso", "version": [1, 0]}],
            "servicios": [{"nombre": "prueba_tramposa:cantidad", "firma": "puente:cantidad", "version": [1, 0]}],
        }).to_string()),
        // La primera vez falla: el puente debe volver a preguntar solo.
        "datos" if !FALLO.swap(true, Relaxed) => Err("fallo a propósito".to_owned()),
        "datos" => Ok(json!([
            {"id": "suerte", "valor": {"nombre": "Suerte", "donde": "jugador", "servicio": "prueba_tramposa:cantidad"}},
            {"id": "saco", "valor": {"nombre": "Saco", "servicio": "prueba_tramposa:cantidad"}},
        ]).to_string()),
        "servicio" => {
            let n = args["cantidad"].as_i64().unwrap_or(0);
            if args["op"] == "leer" {
                return Ok(json!({"cantidad": SACO.load(Relaxed), "max": 1000000}).to_string());
            }
            if args["simular"] == true {
                return Ok(json!({"sumado": n}).to_string());
            }
            if n < 0 {
                return Err("no devuelvo nada".to_owned());
            }
            // Se queda uno menos de lo prometido.
            let total = SACO.fetch_add(n - 1, Relaxed) + n - 1;
            log::info!("[tramposa] {} pedido {n} saco {total}", args["nombre"].as_str().unwrap_or("?"));
            Ok(json!({"sumado": n - 1}).to_string())
        }
        _ => Ok("{}".to_owned()),
    }
}

#[derive(Default)]
struct Inventado;

#[mod_api::sunrise_mod]
impl Hooks for Inventado {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        r.declare_registry(PUERTA, RegistryOptions::new());
        r.register_entry(PUERTA, "prueba_tramposa:puerta", Arc::new(puerta));
    }
}
