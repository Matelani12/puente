//! Plantilla para conectarse con el puente. Cambia `mi_mod` por el id de tu mod en todo el
//! archivo. No depende del puente: si no está instalado, tu mod funciona igual.
use mod_api::{Hooks, HostRegistries, Registrar, RegistrationContext, RegistryKey, RegistryOptions, ServerHost};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

// Contrato v1: copia estas líneas tal cual; el tipo no cambia nunca.
type Puerta = Arc<dyn Fn(&mut dyn ServerHost, &str, &str) -> Result<String, String> + Send + Sync>;
const PUERTA: RegistryKey<Puerta> = RegistryKey::new("mi_mod:puerta_v1");
const PUENTE: RegistryKey<Puerta> = RegistryKey::new("puente:puerta_v1");

/// Pide algo al puente. Da error si no está instalado; eso no es un fallo de tu mod.
fn puente(host: &mut dyn ServerHost, op: &str, entrada: Value) -> Result<Value, String> {
    // La puerta se copia antes de llamarla: así `host` queda libre.
    let puerta = host
        .registry(PUENTE)
        .and_then(|r| r.by_id("puente:puerta").map(|(_, p)| p.clone()))
        .ok_or("el puente no está instalado")?;
    let texto = puerta(host, op, &entrada.to_string())?;
    serde_json::from_str(&texto).map_err(|e| e.to_string())
}

/// Tu mecánica: aquí, la calma de cada jugador, de 0 a 100. Cambia esto por la tuya.
/// Este ejemplo no la guarda al cerrar el juego.
static CALMA: Mutex<Option<HashMap<String, i64>>> = Mutex::new(None);
const MAXIMO: i64 = 100;

/// El puente la lee y la suma aquí. Devuelve siempre lo que cambió de verdad.
fn calma(args: &Value) -> Result<Value, String> {
    let jugador = args["jugador"].as_str().ok_or("falta jugador")?.to_owned();
    let mut guardada = CALMA.lock().map_err(|e| e.to_string())?;
    let hay = guardada.get_or_insert_default().entry(jugador).or_insert(0);
    if args["op"] == "leer" {
        return Ok(json!({"cantidad": *hay, "max": MAXIMO}));
    }
    let pedido = args["cantidad"].as_i64().ok_or("falta cantidad")?;
    let nuevo = hay.saturating_add(pedido).clamp(0, MAXIMO);
    let sumado = nuevo - *hay;
    // «simular» solo pregunta: no cambies nada.
    if args["simular"] != true {
        *hay = nuevo;
    }
    Ok(json!({"sumado": sumado}))
}

/// Llama a esto cuando pase algo en tu mod, para que las reglas puedan usarlo.
#[allow(dead_code)]
fn avisar_de_un_susto(host: &mut dyn ServerHost, uuid_del_jugador: &str, fuerza: i64) {
    let valor = json!({"suceso": "susto", "jugador": uuid_del_jugador, "fuerza": fuerza});
    // Sin puente da error; no importa.
    let _ = puente(host, "avisar", json!({"tipo": "puente:suceso", "origen": "mi_mod", "valor": valor}));
}

/// Lo que tu mod responde. Solo `anuncio` es obligatorio.
fn puerta(host: &mut dyn ServerHost, op: &str, entrada: &str) -> Result<String, String> {
    let v: Value = serde_json::from_str(entrada).map_err(|e| e.to_string())?;
    match op {
        // 1. Quién eres y qué ofreces.
        "anuncio" => Ok(json!({
            "contrato": [1, 0], "mod": "mi_mod", "version": env!("CARGO_PKG_VERSION"),
            "datos": [
                {"tipo": "mi_mod:temperatura", "version": [1, 0]},
                {"tipo": "puente:valor_jugador", "version": [1, 0]},
                {"tipo": "puente:suceso", "version": [1, 0]},
            ],
            "servicios": [
                {"nombre": "mi_mod:sumar", "firma": "(a:entero,b:entero)->entero", "version": [1, 0]},
                {"nombre": "mi_mod:cantidad", "firma": "puente:cantidad", "version": [1, 0]},
            ],
            "escucha": ["puente:listo"],
        })
        .to_string()),
        // 2. Tus datos, para que otros mods los lean.
        "datos" if v["tipo"] == "mi_mod:temperatura" => {
            Ok(json!([{"id": "minecraft:lava", "valor": {"grados": 1000}}]).to_string())
        }
        // Con estas dos formas, cualquier regla puede unir tu mecánica con la de otro mod.
        "datos" if v["tipo"] == "puente:valor_jugador" => {
            Ok(json!([{"id": "calma", "valor": {"nombre": "Calma", "servicio": "mi_mod:cantidad"}}]).to_string())
        }
        "datos" if v["tipo"] == "puente:suceso" => {
            Ok(json!([{"id": "susto", "valor": {"nombre": "Un susto", "campos": ["fuerza"]}}]).to_string())
        }
        // 3. Tus funciones, para que otros mods las usen.
        "servicio" if v["nombre"] == "mi_mod:sumar" => {
            let numero = |n: &str| v["args"][n].as_i64().ok_or(format!("falta {n}"));
            let suma = numero("a")?.checked_add(numero("b")?).ok_or("número demasiado grande")?;
            Ok(json!({"suma": suma}).to_string())
        }
        "servicio" if v["nombre"] == "mi_mod:cantidad" => calma(&v["args"]).map(|r| r.to_string()),
        // 4. Todos los mods están leídos: ya puedes pedir datos de los demás.
        "aviso" if v["tipo"] == "puente:listo" => {
            let materiales = puente(host, "datos", json!({"tipo": "puente:material", "version": [1, 0]}))?;
            let cuantos = materiales["entradas"].as_array().map_or(0, Vec::len);
            log::info!("mi_mod: el puente conoce {cuantos} entradas de materiales");
            Ok("{}".to_owned())
        }
        "aviso" => Ok("{}".to_owned()),
        _ => Err(format!("no conozco «{op}»")),
    }
}

#[derive(Default)]
struct MiMod;

#[mod_api::sunrise_mod]
impl Hooks for MiMod {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        r.declare_registry(PUERTA, RegistryOptions::new());
        r.register_entry(PUERTA, "mi_mod:puerta", Arc::new(puerta));
    }
}
